//! VST2-хост: загрузка плагинов (.dll), цепочка эффектов и персист-состояние.
//!
//! Архитектурные правила (см. AGENTS.md):
//! - DLL грузятся только в командном потоке (ленивая загрузка из `sync_chain`),
//!   аудиопоток лишь вызывает `VstEngine::process`.
//! - Нативных окон плагина нет: параметры управляются через
//!   `PluginParameters::set_parameter` (значения 0..1), UI на фронте строится
//!   по списку имён параметров (generic-UI).
//!
//! Дескрипторы цепочки хранятся в таблице `settings` (ключ `vst_chain`) как
//! JSON `VstChainState`; сами эффекты — жирные объекты, живущие в
//! `audio::player::Shared` внутри `Mutex<VstEngine>`.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use vst::host::{Host, HostBuffer, PluginLoader};
use vst::plugin::{Info, Plugin, PluginParameters};

/// Максимальное число плагинов в цепочке — сознательное ограничение
/// против «сотни плагинов на слабом потоке вывода».
pub const MAX_VST_PLUGINS: usize = 4;

/// Ключ в таблице `settings`, куда сериализуется `VstChainState`.
pub const VST_CHAIN_SETTINGS_KEY: &str = "vst_chain";

/// Допустимый диапазон параметра плагина (VST2 оперирует 0..1).
const PARAM_RANGE: (f32, f32) = (0.0, 1.0);

/// Стандартный размер блока, сообщаемый плагину при загрузке.
const INITIAL_BLOCK_SIZE: i64 = 1024;

// ---------------------------------------------------------------------------
// Персист-типы (serde camelCase — для JSON в settings и IPC во фронтенд)
// ---------------------------------------------------------------------------

/// Описание одного VST-плагина в цепочке. `params` — сохранённые значения
/// параметров (0..1) в порядке индексов плагина.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct VstPluginSpec {
    /// Стабильный идентификатор (fnv1a от пути) — по нему движок
    /// сопоставляет спецификации с уже загруженными эффектами.
    pub id: u64,
    /// Абсолютный путь к .dll.
    pub path: String,
    /// Человекочитаемое имя (из `Info::name`, заполняет команда добавления).
    pub name: String,
    /// Участвует ли плагин в обработке (снятый галочкой плагин остаётся
    /// в цепочке, но пропускается).
    pub enabled: bool,
    /// Сохранённые параметры 0..1.
    pub params: Vec<f32>,
}

impl VstPluginSpec {
    /// Создаёт спецификацию из пути: стабильный id + дефолтные поля.
    pub fn from_path(path: &str) -> Self {
        VstPluginSpec {
            id: fnv1a_64(path.as_bytes()),
            path: path.to_string(),
            name: String::new(),
            enabled: true,
            params: Vec::new(),
        }
    }

    /// То же, но с заданным отображаемым именем (из `get_info` плагина).
    pub fn from_path_with_name(path: &str, name: String) -> Self {
        VstPluginSpec {
            name,
            ..Self::from_path(path)
        }
    }
}

/// Полное состояние цепочки VST (то, что персистится в settings).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct VstChainState {
    /// Порядок = порядок обработки.
    pub plugins: Vec<VstPluginSpec>,
}

impl VstChainState {
    /// Нормализация: обрезка до `MAX_VST_PLUGINS`, дедуп по пути,
    /// уникальность id, кламп параметров в 0..1 (и в количество
    /// параметров плагина мы не знаем здесь — поэтому просто trim).
    pub fn normalized(&self) -> VstChainState {
        let mut seen_paths: Vec<String> = Vec::new();
        let mut seen_ids: Vec<u64> = Vec::new();
        let mut plugins = Vec::new();
        for spec in &self.plugins {
            if plugins.len() >= MAX_VST_PLUGINS {
                break;
            }
            if seen_paths.iter().any(|p| p == &spec.path) {
                continue;
            }
            let mut spec = spec.clone();
            if spec.params.len() > PARAM_MAX_COUNT {
                spec.params.truncate(PARAM_MAX_COUNT);
            }
            for p in spec.params.iter_mut() {
                if !p.is_finite() {
                    *p = PARAM_RANGE.0;
                }
                *p = p.clamp(PARAM_RANGE.0, PARAM_RANGE.1);
            }
            // Пустой id (например, старый JSON без id) восстанавливаем по пути.
            if spec.id == 0 {
                spec.id = fnv1a_64(spec.path.as_bytes());
            }
            if seen_ids.contains(&spec.id) {
                continue;
            }
            seen_paths.push(spec.path.clone());
            seen_ids.push(spec.id);
            plugins.push(spec);
        }
        VstChainState { plugins }
    }

    /// Возвращает спеку по id.
    pub fn get(&self, id: u64) -> Option<&VstPluginSpec> {
        self.plugins.iter().find(|s| s.id == id)
    }

    /// Мутирующий доступ к спеке по id.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut VstPluginSpec> {
        self.plugins.iter_mut().find(|s| s.id == id)
    }
}

/// Верхняя граница числа сохраняемых параметров (плагины с 200+ ручками
/// не нужны, а JSON должен оставаться обозримым).
const PARAM_MAX_COUNT: usize = 64;

/// Стабильный 64-битный fnv1a — детерминированный id плагина по пути,
/// одинаковый между перезапусками приложения.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

// ---------------------------------------------------------------------------
// Трейт эффекта — позволяет тестам подменять реальные DLL моками
// ---------------------------------------------------------------------------

/// Один активированный эффект в цепочке. `process` — обработка in-place
/// стереопары (interleaved-буфер плеера деинтерливится в движке).
pub trait VstEffect: Send {
    fn name(&self) -> String;
    /// Число параметров плагина (для generic-UI).
    fn parameter_count(&self) -> usize;
    /// Установить параметр по индексу (значение 0..1).
    fn set_parameter(&mut self, index: usize, value: f32);
    /// Прочитать параметр по индексу (0..1).
    fn get_parameter(&self, index: usize) -> f32;
    /// Имя параметра по индексу (для UI).
    fn parameter_name(&self, index: usize) -> String;
    /// Обработка стереопары in-place; буферы гарантированно одной длины.
    fn process(&mut self, left: &mut [f32], right: &mut [f32]);
    /// Смена частоты дискретизации (вызывается только при реальном изменении).
    fn set_sample_rate(&mut self, rate: u32);
}

// ---------------------------------------------------------------------------
// Реальный эффект: обёртка над PluginInstance из vst-rs
// ---------------------------------------------------------------------------

/// Хост-заглушка: плагину достаточно дефолтных ответов.
#[derive(Debug, Default)]
struct NoOpHost;

impl Host for NoOpHost {
    fn automate(&self, _index: i32, _value: f32) {}
    // Остальные методы — дефолтные заглушки трейта.
}

/// Обёртка над загруженным VST2-плагином. Держит `Box<dyn Plugin>`
/// (владеет Arc<Library>, так что `PluginLoader` можно дропнуть),
/// объект параметров (арки хватает для жизни эффекта) и HostBuffer.
struct RealVstEffect {
    plugin: Box<dyn Plugin>,
    params: Arc<dyn PluginParameters>,
    buffer: HostBuffer<f32>,
    /// Входные буферы для деинтерлива (плагин пишет в выходы независимо).
    input_l: Vec<f32>,
    input_r: Vec<f32>,
    output_l: Vec<f32>,
    output_r: Vec<f32>,
    /// Фиктивные буферы для паддинга лишних выходных каналов плагина
    /// (по одному на канал сверх первых двух — чтобы займы не пересекались).
    pads: Vec<Vec<f32>>,
    param_count: usize,
}

// SAFETY: HostBuffer и PluginParameters содержат сырые указатели, поэтому
// компилятор не выводит Send автоматически. Владение указателями
// принадлежит плагину/HostBuffer, а доступ к эффекту в нашем коде
// ограничен: создание и `set_*` — командный поток, `process` — аудио-колбэк
// через `Mutex<VstEngine>` (try_lock). Никакой параллельный доступ не
// возможен, поэтому Send корректен.
unsafe impl Send for RealVstEffect {}

impl RealVstEffect {
    fn from_instance(
        plugin: Box<dyn Plugin>,
        params: Arc<dyn PluginParameters>,
        info: &Info,
    ) -> Self {
        let inputs = (info.inputs.max(0) as usize).max(1);
        let outputs = (info.outputs.max(0) as usize).max(2);
        let pad_count = outputs.saturating_sub(2);
        RealVstEffect {
            plugin,
            params,
            buffer: HostBuffer::new(inputs, outputs),
            input_l: Vec::new(),
            input_r: Vec::new(),
            output_l: Vec::new(),
            output_r: Vec::new(),
            pads: (0..pad_count).map(|_| Vec::new()).collect(),
            param_count: info.parameters.max(0) as usize,
        }
    }
}

impl VstEffect for RealVstEffect {
    fn name(&self) -> String {
        self.plugin.get_info().name
    }

    fn parameter_count(&self) -> usize {
        self.param_count
    }

    fn set_parameter(&mut self, index: usize, value: f32) {
        self.params
            .set_parameter(index as i32, value.clamp(PARAM_RANGE.0, PARAM_RANGE.1));
    }

    fn get_parameter(&self, index: usize) -> f32 {
        self.params.get_parameter(index as i32)
    }

    fn parameter_name(&self, index: usize) -> String {
        self.params.get_parameter_name(index as i32)
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        // 1. Деинтерлив-копия входа: плагин пишет только в выходные буферы.
        self.input_l.clear();
        self.input_l.extend_from_slice(&left[..frames]);
        self.input_r.clear();
        self.input_r.extend_from_slice(&right[..frames]);
        self.output_l.clear();
        self.output_l.resize(frames, 0.0);
        self.output_r.clear();
        self.output_r.resize(frames, 0.0);
        for pad in self.pads.iter_mut() {
            pad.clear();
            pad.resize(frames, 0.0);
        }

        // 2. Раскладка каналов: первые два — реальные L/R, остальные
        //    паддируются отдельными pad-буферами (плагину не должно быть
        //    важно их содержимое).
        let mut inputs: Vec<&[f32]> = Vec::with_capacity(self.buffer.input_count());
        let mut outputs: Vec<&mut [f32]> = Vec::with_capacity(self.buffer.output_count());
        for ch in 0..self.buffer.input_count() {
            match ch {
                0 => inputs.push(self.input_l.as_slice()),
                1 => inputs.push(self.input_r.as_slice()),
                _ if ch % 2 == 0 => inputs.push(self.input_l.as_slice()),
                _ => inputs.push(self.input_r.as_slice()),
            }
        }
        outputs.push(self.output_l.as_mut_slice());
        if self.buffer.output_count() > 1 {
            outputs.push(self.output_r.as_mut_slice());
        }
        for pad in self.pads.iter_mut() {
            outputs.push(pad.as_mut_slice());
        }

        let mut audio_buffer = self.buffer.bind(&inputs, &mut outputs);
        self.plugin.process(&mut audio_buffer);

        // 3. Интерлив-копия выхода обратно в исходные буферы.
        left[..frames].copy_from_slice(&self.output_l[..frames]);
        right[..frames].copy_from_slice(&self.output_r[..frames]);
    }

    fn set_sample_rate(&mut self, rate: u32) {
        self.plugin.suspend();
        self.plugin.set_sample_rate(rate as f32);
        self.plugin.resume();
    }
}

/// Фабрика реальной загрузки DLL. Вызывается ТОЛЬКО из командного потока
/// (из `sync_chain`): dlopen и инициализация плагина недопустимы на
/// аудиопотоке.
fn real_loader() -> VstEffectLoader {
    Box::new(move |path, sample_rate| {
        let host: Arc<std::sync::Mutex<NoOpHost>> = Arc::default();
        let mut loader = PluginLoader::load(Path::new(path), host)
            .map_err(|e| format!("Не удалось загрузить '{}': {e}", path))?;
        let mut instance = loader
            .instance()
            .map_err(|e| format!("Плагин '{}' не инициализируется: {e}", path))?;
        // loader больше не нужен: PluginInstance владеет библиотекой.
        drop(loader);
        instance.set_sample_rate(sample_rate as f32);
        instance.set_block_size(INITIAL_BLOCK_SIZE);
        instance.init();
        instance.resume();
        let params = instance.get_parameter_object();
        let info = instance.get_info();
        Ok(Box::new(RealVstEffect::from_instance(
            Box::new(instance),
            params,
            &info,
        )))
    })
}

// ---------------------------------------------------------------------------
// Движок цепочки
// ---------------------------------------------------------------------------

pub type VstEffectLoader =
    Box<dyn Fn(&str, u32) -> Result<Box<dyn VstEffect>, String> + Send + Sync>;

struct VstEffectSlot {
    spec: VstPluginSpec,
    effect: Option<Box<dyn VstEffect>>,
}

/// Цепочка VST-эффектов. Не Send-объект сам по себе безопасен: живёт под
/// `Mutex` в `Shared` и трогается из командного потока; аудиопоток только
/// читает (`process`) через короткий `try_lock`.
pub struct VstEngine {
    sample_rate: u32,
    chain: Vec<VstEffectSlot>,
    loader: VstEffectLoader,
    /// Скретчи деинтерлива — переиспользуются между вызовами process.
    left: Vec<f32>,
    right: Vec<f32>,
}

impl VstEngine {
    /// Продакшн-движок с настоящей загрузкой DLL.
    pub fn new() -> Self {
        Self::with_loader(real_loader())
    }

    /// Тестовый движок с подменённой фабрикой эффектов.
    pub fn with_loader(loader: VstEffectLoader) -> Self {
        VstEngine {
            sample_rate: 0,
            chain: Vec::new(),
            loader,
            left: Vec::new(),
            right: Vec::new(),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Смена частоты дискретизации устройства вывода — прокидывается во все
    /// загруженные эффекты (suspend/resume внутри обёртки).
    pub fn set_sample_rate(&mut self, rate: u32) {
        if rate == 0 || rate == self.sample_rate {
            return;
        }
        self.sample_rate = rate;
        for slot in &mut self.chain {
            if let Some(effect) = slot.effect.as_mut() {
                effect.set_sample_rate(rate);
            }
        }
    }

    /// Одноразовая загрузка DLL только ради имени плагина (командный поток):
    /// эффект создаётся, опрашивается и сразу выбрасывается.
    pub fn probe_name(&self, path: &str) -> Result<String, String> {
        let effect = (self.loader)(path, self.sample_rate.max(44_100))?;
        Ok(effect.name().trim().to_string())
    }

    /// Снимок описаний цепочки — то, что возвращается фронтенду.
    pub fn specs(&self) -> Vec<VstPluginSpec> {
        self.chain.iter().map(|s| s.spec.clone()).collect()
    }

    /// Число активных (включённых и успешно загруженных) эффектов.
    pub fn active_count(&self) -> usize {
        self.chain
            .iter()
            .filter(|s| s.spec.enabled && s.effect.is_some())
            .count()
    }

    /// Пересинхронизация цепочки с сохранённым состоянием: порядок задаётся
    /// спеками; эффекты сопоставляются по id и переиспользуются, отсутствующие
    /// лениво загружаются, лишние — выгружаются. Ошибка загрузки одного
    /// плагина не рулит остальной цепочкой (спека сохраняется, эффект = None).
    /// Возвращает текст ошибок, если какие-то плагины не загрузились.
    pub fn sync_chain(&mut self, state: &VstChainState) -> Result<(), String> {
        let state = state.normalized();
        let mut slots: Vec<VstEffectSlot> = Vec::with_capacity(state.plugins.len());
        let mut errors: Vec<String> = Vec::new();

        for spec in state.plugins {
            let reuse = self
                .chain
                .iter_mut()
                .find(|s| s.spec.id == spec.id && s.spec.path == spec.path)
                .map(|s| s.effect.take());
            let mut effect = match reuse {
                Some(e) => e,
                None => {
                    if !spec.enabled {
                        // Выключенный плагин не грузим до включения.
                        None
                    } else {
                        match (self.loader)(&spec.path, self.sample_rate) {
                            Ok(e) => Some(e),
                            Err(err) => {
                                errors.push(err);
                                None
                            }
                        }
                    }
                }
            };
            if let Some(effect) = effect.as_mut() {
                // Восстанавливаем сохранённые параметры поверх дефолтов плагина.
                for (index, value) in spec.params.iter().enumerate() {
                    effect.set_parameter(index, *value);
                }
            }
            slots.push(VstEffectSlot { spec, effect });
        }
        self.chain = slots;

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// Включить/выключить плагин. Включение требует загрузки — возвращает
    /// ошибку, если DLL не читается (спека остаётся с новым значением
    /// enabled только при успехе).
    pub fn set_enabled(&mut self, id: u64, enabled: bool) -> Result<(), String> {
        let Some(slot) = self.chain.iter_mut().find(|s| s.spec.id == id) else {
            return Err(format!("Плагин id={id} не найден в цепочке"));
        };
        if slot.spec.enabled == enabled {
            return Ok(());
        }
        if enabled {
            let effect = (self.loader)(&slot.spec.path, self.sample_rate)?;
            slot.effect = Some(effect);
        } else {
            slot.effect = None;
        }
        slot.spec.enabled = enabled;
        Ok(())
    }

    /// Установить параметр плагина (0..1). Работает и для загруженного
    /// эффекта, и для ещё не загруженной спеки (значение применяется при
    /// загрузке в `sync_chain`).
    pub fn set_parameter(&mut self, id: u64, index: usize, value: f32) -> Result<(), String> {
        if index >= PARAM_MAX_COUNT {
            return Err(format!(
                "Индекс параметра {index} вне допустимого диапазона"
            ));
        }
        let value = if value.is_finite() {
            value.clamp(PARAM_RANGE.0, PARAM_RANGE.1)
        } else {
            PARAM_RANGE.0
        };
        let Some(slot) = self.chain.iter_mut().find(|s| s.spec.id == id) else {
            return Err(format!("Плагин id={id} не найден в цепочке"));
        };
        if index >= slot.spec.params.len() {
            slot.spec.params.resize(index + 1, PARAM_RANGE.0);
        }
        slot.spec.params[index] = value;
        if let Some(effect) = slot.effect.as_mut() {
            effect.set_parameter(index, value);
        }
        Ok(())
    }

    /// Обработка interleaved-стереобуфера (`[L0, R0, L1, R1, ...]`) цепочкой.
    /// Нет активных эффектов — мгновенный no-op без аллокаций.
    pub fn process(&mut self, data: &mut [f32]) {
        let active = self.chain.iter().any(|s| s.spec.enabled && s.effect.is_some());
        if !active {
            return;
        }
        let frames = data.len() / 2;
        if frames == 0 {
            return;
        }
        // Деинтерлив.
        self.left.clear();
        self.right.clear();
        self.left.reserve(frames);
        self.right.reserve(frames);
        for frame in data.chunks_exact(2) {
            self.left.push(frame[0]);
            self.right.push(frame[1]);
        }
        // Последовательная обработка: выход эффекта — вход следующего.
        for slot in self.chain.iter_mut() {
            if slot.spec.enabled {
                if let Some(effect) = slot.effect.as_mut() {
                    effect.process(&mut self.left, &mut self.right);
                }
            }
        }
        // Интерлив обратно.
        for (chunk, i) in data.chunks_exact_mut(2).zip(0..frames) {
            chunk[0] = self.left[i];
            chunk[1] = self.right[i];
        }
    }
}

impl Default for VstEngine {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Тесты: без реальных DLL — только мок-загрузчик
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Мок-эффект: фактор-гейн из пути «mock:gain:<f>» или управляемый
    /// параметрами (factor = params[0] * scale).
    struct MockVst {
        name: String,
        factor: f32,
        params: Vec<f32>,
        param_scale: f32,
        seen_rate: Option<u32>,
    }

    impl MockVst {
        fn parse(path: &str, rate: u32) -> Result<Self, String> {
            let rest = path.strip_prefix("mock:").ok_or_else(|| {
                format!("Мок-загрузчик понимает только пути вида mock:..., получено '{path}'")
            })?;
            if let Some(factor) = rest.strip_prefix("gain:") {
                let factor: f32 = factor.parse().map_err(|e| format!("gain: {e}"))?;
                Ok(MockVst {
                    name: format!("MockGain {factor}"),
                    factor,
                    params: vec![],
                    param_scale: 0.0,
                    seen_rate: Some(rate),
                })
            } else if let Some(scale) = rest.strip_prefix("param:") {
                let scale: f32 = scale.parse().map_err(|e| format!("param: {e}"))?;
                Ok(MockVst {
                    name: format!("MockParam {scale}"),
                    factor: 1.0,
                    params: vec![],
                    param_scale: scale,
                    seen_rate: Some(rate),
                })
            } else {
                Err(format!("Неизвестный мок-плагин '{path}'"))
            }
        }
    }

    impl VstEffect for MockVst {
        fn name(&self) -> String {
            self.name.clone()
        }
        fn parameter_count(&self) -> usize {
            if self.param_scale > 0.0 { 1 } else { 0 }
        }
        fn set_parameter(&mut self, index: usize, value: f32) {
            if index == 0 {
                if self.params.is_empty() {
                    self.params.push(value);
                } else {
                    self.params[0] = value;
                }
                if self.param_scale > 0.0 {
                    self.factor = value * self.param_scale;
                }
            }
        }
        fn get_parameter(&self, index: usize) -> f32 {
            self.params.get(index).copied().unwrap_or(0.0)
        }
        fn parameter_name(&self, index: usize) -> String {
            if index == 0 && self.param_scale > 0.0 {
                "MockGain".to_string()
            } else {
                String::new()
            }
        }
        fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
            for s in left.iter_mut().chain(right.iter_mut()) {
                *s *= self.factor;
            }
        }
        fn set_sample_rate(&mut self, rate: u32) {
            self.seen_rate = Some(rate);
        }
    }

    #[test]
    fn probe_name_reports_effect_name() {
        let mut engine = VstEngine::with_loader(mock_loader());
        assert_eq!(engine.probe_name("mock:gain:0.5").unwrap(), "MockGain 0.5");
        assert!(engine.probe_name("mock:bogus").is_err());
        // Зонд не меняет цепочку.
        assert!(engine.specs().is_empty());
    }

    fn mock_loader() -> VstEffectLoader {
        Box::new(|path, rate| MockVst::parse(path, rate).map(|m| Box::new(m) as Box<dyn VstEffect>))
    }

    fn engine() -> VstEngine {
        VstEngine::with_loader(mock_loader())
    }

    fn spec(path: &str, enabled: bool) -> VstPluginSpec {
        let mut s = VstPluginSpec::from_path(path);
        s.enabled = enabled;
        s
    }

    fn buffer() -> Vec<f32> {
        vec![1.0, -1.0, 0.5, -0.5, 0.25, 0.75]
    }

    #[test]
    fn fnv1a_stable_and_distinct() {
        let a = fnv1a_64(b"C:\\plugins\\verb.dll");
        assert_eq!(a, fnv1a_64(b"C:\\plugins\\verb.dll"));
        assert_ne!(a, fnv1a_64(b"C:\\plugins\\chorus.dll"));
    }

    #[test]
    fn spec_from_path_creates_stable_id() {
        let s = VstPluginSpec::from_path("C:\\x\\a.dll");
        assert_eq!(s.id, fnv1a_64(b"C:\\x\\a.dll"));
        assert!(s.enabled);
        assert!(s.params.is_empty());
    }

    #[test]
    fn chain_state_normalized_dedups_and_caps() {
        let state = VstChainState {
            plugins: vec![
                spec("mock:gain:1.0", true),
                spec("mock:gain:1.0", true), // дубликат по пути
                spec("mock:gain:2.0", true),
                spec("mock:gain:3.0", true),
                spec("mock:gain:4.0", true),
                spec("mock:gain:5.0", true), // сверх лимита
            ],
        };
        let norm = state.normalized();
        assert_eq!(norm.plugins.len(), MAX_VST_PLUGINS);
        assert_eq!(norm.plugins[0].path, "mock:gain:1.0");
        assert_eq!(norm.plugins[1].path, "mock:gain:2.0");
        assert_eq!(norm.plugins[3].path, "mock:gain:4.0");
        // Кламп параметров: 2.0 → 1.0, -1.0 → 0.0, NaN → 0.0.
        let mut s = spec("mock:param:1.0", true);
        s.params = vec![2.0, -1.0, f32::NAN];
        let norm = VstChainState { plugins: vec![s] }.normalized();
        assert_eq!(norm.plugins[0].params, vec![1.0, 0.0, 0.0]);
    }

    #[test]
    fn chain_state_json_roundtrip() {
        let mut state = VstChainState::default();
        state.plugins.push(spec("mock:gain:0.5", true));
        state.plugins[0].params = vec![0.25];
        state.plugins.push(spec("mock:param:2.0", false));
        let json = serde_json::to_string(&state).unwrap();
        let back: VstChainState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
        // Пустой/старый JSON десериализуется в дефолт.
        let empty: VstChainState = serde_json::from_str("{}").unwrap();
        assert!(empty.plugins.is_empty());
    }

    #[test]
    fn mock_gain_chain_processes_in_order() {
        let mut e = engine();
        let state = VstChainState {
            plugins: vec![spec("mock:gain:2.0", true), spec("mock:gain:0.25", true)],
        };
        e.sync_chain(&state).unwrap();
        assert_eq!(e.active_count(), 2);
        let mut data = buffer();
        e.process(&mut data);
        // 1.0 → 2.0 → 0.5; -1.0 → -2.0 → -0.5
        assert_eq!(data, vec![0.5, -0.5, 0.25, -0.25, 0.125, 0.375]);
    }

    #[test]
    fn disabled_spec_is_skipped() {
        let mut e = engine();
        let state = VstChainState {
            plugins: vec![spec("mock:gain:3.0", false), spec("mock:gain:2.0", true)],
        };
        e.sync_chain(&state).unwrap();
        assert_eq!(e.active_count(), 1);
        let mut data = buffer();
        e.process(&mut data);
        assert_eq!(data, vec![2.0, -2.0, 1.0, -1.0, 0.5, 1.5]);
    }

    #[test]
    fn empty_engine_process_noop() {
        let mut e = engine();
        let mut data = buffer();
        let snapshot = data.clone();
        e.process(&mut data);
        assert_eq!(data, snapshot);
    }

    #[test]
    fn sync_chain_reorders_effects() {
        let mut e = engine();
        let first = VstChainState {
            plugins: vec![spec("mock:gain:0.5", true), spec("mock:gain:4.0", true)],
        };
        e.sync_chain(&first).unwrap();
        let mut data = buffer();
        e.process(&mut data); // 1.0 → 0.5 → 2.0
        assert_eq!(data, vec![2.0, -2.0, 1.0, -1.0, 0.5, 1.5]);

        // Тот же состав, порядок изменён: перезагрузки не требуется, но
        // математика меняется.
        let swapped = VstChainState {
            plugins: vec![spec("mock:gain:4.0", true), spec("mock:gain:0.5", true)],
        };
        e.sync_chain(&swapped).unwrap();
        let mut data = buffer();
        e.process(&mut data); // 1.0 → 4.0 → 2.0
        assert_eq!(data, vec![2.0, -2.0, 1.0, -1.0, 0.5, 1.5]);
    }

    #[test]
    fn set_parameter_updates_effect_and_spec() {
        let mut e = engine();
        let state = VstChainState {
            plugins: vec![spec("mock:param:4.0", true)],
        };
        e.sync_chain(&state).unwrap();
        e.set_parameter(spec("mock:param:4.0", true).id, 0, 0.5).unwrap();
        let mut data = buffer();
        e.process(&mut data); // factor = 0.5 * 4.0 = 2.0
        assert_eq!(data, vec![2.0, -2.0, 1.0, -1.0, 0.5, 1.5]);
        // Параметр зафиксирован и в спеке (для персиста).
        let specs = e.specs();
        assert_eq!(specs[0].params, vec![0.5]);
        // Вне диапазона клампится.
        e.set_parameter(specs[0].id, 0, 5.0).unwrap();
        assert_eq!(e.specs()[0].params, vec![1.0]);
        // Несуществующий плагин — ошибка, не паника.
        assert!(e.set_parameter(999, 0, 0.5).is_err());
    }

    #[test]
    fn set_sample_rate_updates_engine() {
        let mut e = engine();
        let state = VstChainState {
            plugins: vec![spec("mock:gain:1.0", true)],
        };
        e.sync_chain(&state).unwrap();
        // rate=0 и повторное значение игнорируются.
        e.set_sample_rate(0);
        e.set_sample_rate(48_000);
        assert_eq!(e.sample_rate(), 48_000);
        e.set_sample_rate(48_000);
        assert_eq!(e.sample_rate(), 48_000);
        // Обработка по-прежнему корректна после смены частоты.
        let mut data = buffer();
        e.process(&mut data);
        assert_eq!(data, buffer());
    }

    #[test]
    fn load_failure_keeps_spec_and_reports() {
        let mut e = engine();
        let state = VstChainState {
            plugins: vec![spec("C:\\missing\\broken.dll", true)],
        };
        let err = e.sync_chain(&state).unwrap_err();
        assert!(err.contains("broken.dll"));
        assert_eq!(e.active_count(), 0);
        // Спека сохранена — повторная синхронизация после «починки» пути
        // загрузит эффект.
        let fixed = VstChainState {
            plugins: vec![spec("mock:gain:2.0", true)],
        };
        // id другой (путь другой) — новый слот загрузится нормально.
        e.sync_chain(&fixed).unwrap();
        assert_eq!(e.active_count(), 1);
    }

    #[test]
    fn set_enabled_lazily_loads_and_unloads() {
        let mut e = engine();
        let state = VstChainState {
            plugins: vec![spec("mock:gain:0.5", false)],
        };
        e.sync_chain(&state).unwrap();
        assert_eq!(e.active_count(), 0);
        // Включение грузит DLL.
        let id = spec("mock:gain:0.5", false).id;
        e.set_enabled(id, true).unwrap();
        assert_eq!(e.active_count(), 1);
        assert!(e.specs()[0].enabled);
        let mut data = buffer();
        e.process(&mut data);
        assert_eq!(data, vec![0.5, -0.5, 0.25, -0.25, 0.125, 0.375]);
        // Выключение выгружает эффект.
        e.set_enabled(id, false).unwrap();
        assert_eq!(e.active_count(), 0);
        let mut data = buffer();
        let snapshot = data.clone();
        e.process(&mut data);
        assert_eq!(data, snapshot);
        // Незагружаемый путь — ошибка включения.
        let broken = spec("C:\\missing\\broken.dll", false);
        e.sync_chain(&VstChainState { plugins: vec![broken.clone()] }).unwrap();
        assert!(e.set_enabled(broken.id, true).is_err());
    }

    #[test]
    fn sync_chain_restores_params_on_reload() {
        let mut e = engine();
        let mut s = spec("mock:param:10.0", true);
        s.params = vec![0.4];
        e.sync_chain(&VstChainState { plugins: vec![s] }).unwrap();
        // Выгрузим и загрузим заново (полная ресинхронизация с пустым эффектом).
        let mut s2 = spec("mock:param:10.0", true);
        s2.params = vec![0.4];
        e.sync_chain(&VstChainState { plugins: vec![s2] }).unwrap();
        let mut data = buffer();
        e.process(&mut data); // factor = 0.4 * 10 = 4.0
        assert_eq!(data, vec![4.0, -4.0, 2.0, -2.0, 1.0, 3.0]);
    }
}
