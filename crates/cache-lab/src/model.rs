use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::{Path, PathBuf},
    sync::Arc,
};

use cache_core::*;
use gpui::*;
use gpui_component::{
    IndexPath,
    input::{InputEvent, InputState},
    select::{SelectEvent, SelectItem, SelectState},
};

#[derive(Clone)]
pub(crate) struct MenuOption {
    id: &'static str,
    title: &'static str,
}

impl SelectItem for MenuOption {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        self.title.into()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }
}

pub(crate) type Menu = Entity<SelectState<Vec<MenuOption>>>;

actions!(
    cache_lab,
    [FirstStep, PreviousStep, NextStep, LastStep, RunExperiment]
);

/// Step through a result with the arrow, Home and End keys; run with ⌘↩.
/// Focused inputs keep these keys for editing.
pub(crate) fn bind_keys(cx: &mut App) {
    let context = Some("CacheLab");
    cx.bind_keys([
        KeyBinding::new("left", PreviousStep, context),
        KeyBinding::new("right", NextStep, context),
        KeyBinding::new("home", FirstStep, context),
        KeyBinding::new("end", LastStep, context),
        KeyBinding::new("secondary-enter", RunExperiment, context),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Manual,
    Generator,
    File,
}

pub(crate) enum ParameterInput {
    Text(Entity<InputState>),
    Choice(Menu),
}

impl ParameterInput {
    fn value(&self, cx: &App) -> String {
        match self {
            Self::Text(input) => input.read(cx).value().trim().to_owned(),
            Self::Choice(menu) => selected(menu, cx).to_owned(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Sequence {
    pub description: String,
    pub addresses: Arc<[u64]>,
    pub summary: Option<(u64, SequenceSummary)>,
}

impl Sequence {
    fn new(description: String, addresses: Vec<u64>) -> Self {
        Self {
            description,
            addresses: addresses.into(),
            summary: None,
        }
    }

    fn summarize(&mut self, geometry: Geometry) {
        let block_size = geometry.config().block_size;
        if !self.summary.is_some_and(|(size, _)| size == block_size) {
            self.summary = SequenceSummary::new(&self.addresses, geometry)
                .map(|summary| (block_size, summary));
        }
    }
}

enum SequenceRequest {
    Manual(SharedString),
    Prepared(Sequence),
    Generate(&'static Workload, Vec<String>),
}

#[derive(Debug)]
pub(crate) struct FormError {
    pub parameter: Option<usize>,
    pub message: String,
}

impl FormError {
    fn plain(message: impl Into<String>) -> Self {
        Self {
            parameter: None,
            message: message.into(),
        }
    }
}

impl SequenceRequest {
    fn prepare(self, geometry: Geometry) -> Result<Sequence, FormError> {
        let mut sequence = match self {
            Self::Manual(text) => {
                let addresses =
                    parse_manual(&text).map_err(|error| FormError::plain(error.to_string()))?;
                return Ok(Sequence::new("手动输入".into(), addresses));
            }
            Self::Prepared(sequence) => sequence,
            Self::Generate(workload, values) => {
                let generated =
                    workload
                        .generate(&values, geometry)
                        .map_err(|error| FormError {
                            parameter: error.parameter,
                            message: error.message,
                        })?;
                Sequence::new(generated.description, generated.addresses)
            }
        };
        sequence.summarize(geometry);
        Ok(sequence)
    }
}

pub(crate) struct DisplayedRun {
    pub experiment: Experiment,
    pub left: Cursor,
    pub right: Option<Cursor>,
    pub step: u32,
    pub description: String,
    revision: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct Example {
    pub name: &'static str,
    pub workload: Option<&'static str>,
    pub manual: &'static str,
    pub policies: (&'static str, &'static str),
    /// Hit-rate window: one point per round of the workload.
    pub chart_window: u32,
}

const PROTECTION: (&str, &str) = ("lru", "protected-lru");
const AGING: (&str, &str) = ("protected-lru", "aging-protected-lru");

pub(crate) const EXAMPLES: &[Example] = &[
    Example {
        name: "A1 复用保护",
        workload: None,
        manual: "0x00  0x00  0x04  0x08  0x00",
        policies: PROTECTION,
        chart_window: 1,
    },
    Example {
        name: "A2 保护的代价",
        workload: None,
        manual: "0x00  0x00  0x04  0x08  0x04  0x08",
        policies: PROTECTION,
        chart_window: 1,
    },
    Example {
        name: "B7 热点加扫描",
        workload: Some("hot-scan"),
        manual: "",
        policies: PROTECTION,
        chart_window: 16,
    },
    Example {
        name: "B8 阶段切换",
        workload: Some("phases"),
        manual: "",
        policies: PROTECTION,
        chart_window: 8,
    },
    Example {
        name: "B7 · 衰减保护",
        workload: Some("hot-scan"),
        manual: "",
        policies: AGING,
        chart_window: 16,
    },
    Example {
        name: "B8 · 衰减保护",
        workload: Some("phases"),
        manual: "",
        policies: AGING,
        chart_window: 8,
    },
];

pub(crate) const DECAY_CLOCKS: [(&str, &str); 2] = [("set", "本组替换"), ("global", "全局访问")];

pub(crate) struct Lab {
    pub fields: [Entity<InputState>; 4],
    pub manual: Entity<InputState>,
    pub primary: Menu,
    pub secondary: Menu,
    pub aging_fields: [Entity<InputState>; 2],
    pub decay_clock: Menu,
    pub workload: Menu,
    pub parameters: Vec<ParameterInput>,
    pub source: Source,
    pub generated: Option<Sequence>,
    pub imported: Option<Sequence>,
    pub form_error: Option<FormError>,
    pub run_error: Option<String>,
    pub notice: Option<String>,
    pub busy: Option<&'static str>,
    pub result: Option<DisplayedRun>,
    pub jump: Entity<InputState>,
    pub chart_window: Entity<InputState>,
    pub timeline: UniformListScrollHandle,
    pub focus: FocusHandle,
    pub cache_scroll: [UniformListScrollHandle; 2],
    revision: u64,
    subscriptions: Vec<Subscription>,
    parameter_subscriptions: Vec<Subscription>,
}

fn text_input(
    value: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).default_value(value))
}

fn menu(
    items: impl IntoIterator<Item = (&'static str, &'static str)>,
    selected: &str,
    window: &mut Window,
    cx: &mut App,
) -> Menu {
    let items: Vec<_> = items
        .into_iter()
        .map(|(id, title)| MenuOption { id, title })
        .collect();
    let index = items
        .iter()
        .position(|item| item.id == selected)
        .expect("registered menu option");
    cx.new(|cx| SelectState::new(items, Some(IndexPath::default().row(index)), window, cx))
}

pub(crate) fn selected(menu: &Menu, cx: &App) -> &'static str {
    menu.read(cx).selected_value().copied().unwrap_or_default()
}

impl Lab {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let names = policies().iter().map(|p| (p.id, p.name));
        let default = Config::default();
        let aging_default = AgingOptions::default();
        let fields = [
            default.capacity,
            default.block_size,
            default.ways as u64,
            default.seed,
        ]
        .map(|value| text_input(value.to_string(), window, cx));
        let mut lab = Self {
            fields,
            manual: cx.new(|cx| {
                InputState::new(window, cx)
                    .multi_line(true)
                    .rows(3)
                    .placeholder("空格、逗号或换行分隔，如 0x00 0x10 32")
                    .default_value("0x00  0x00  0x40  0x80  0x00")
            }),
            primary: menu(names.clone(), "lru", window, cx),
            secondary: menu(
                [("", "不对照")].into_iter().chain(names),
                "protected-lru",
                window,
                cx,
            ),
            aging_fields: [aging_default.strength(), aging_default.decay()]
                .map(|value| text_input(value.to_string(), window, cx)),
            decay_clock: menu(DECAY_CLOCKS, "set", window, cx),
            workload: menu(
                workloads().iter().map(|item| (item.id, item.name)),
                "scan",
                window,
                cx,
            ),
            parameters: Vec::new(),
            source: Source::Manual,
            generated: None,
            imported: None,
            form_error: None,
            run_error: None,
            notice: None,
            busy: None,
            result: None,
            jump: text_input("0", window, cx),
            chart_window: text_input("1000", window, cx),
            timeline: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            cache_scroll: std::array::from_fn(|_| UniformListScrollHandle::new()),
            revision: 0,
            subscriptions: Vec::new(),
            parameter_subscriptions: Vec::new(),
        };
        for (index, field) in lab.fields.iter().enumerate() {
            lab.subscriptions.push(cx.subscribe_in(
                field,
                window,
                move |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        if index == 1 {
                            this.update_block_default(window, cx);
                        }
                        this.changed(matches!(index, 1 | 3), cx);
                    }
                    InputEvent::PressEnter { .. } => this.run(window, cx),
                    _ => {}
                },
            ));
        }
        lab.subscriptions.push(cx.subscribe_in(
            &lab.manual,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change if this.source == Source::Manual => this.changed(false, cx),
                InputEvent::PressEnter { secondary: true } => this.run(window, cx),
                _ => {}
            },
        ));
        for field in &lab.aging_fields {
            lab.subscriptions.push(cx.subscribe_in(
                field,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.changed(false, cx),
                    InputEvent::PressEnter { .. } => this.run(window, cx),
                    _ => {}
                },
            ));
        }
        for state in [&lab.primary, &lab.secondary, &lab.decay_clock] {
            lab.subscriptions
                .push(cx.subscribe(state, |this, _, _: &SelectEvent<_>, cx| {
                    this.changed(false, cx)
                }));
        }
        lab.subscriptions.push(cx.subscribe_in(
            &lab.workload,
            window,
            |this, _, _: &SelectEvent<_>, window, cx| {
                this.reset_parameters(window, cx);
                this.changed(true, cx);
            },
        ));
        lab.subscriptions.push(cx.subscribe_in(
            &lab.jump,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.jump_to_input(window, cx);
                }
            },
        ));
        lab.subscriptions.push(
            cx.subscribe(&lab.chart_window, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );
        lab.reset_parameters(window, cx);
        window.focus(&lab.focus);
        lab
    }

    fn changed(&mut self, clear_generated: bool, cx: &mut Context<Self>) {
        self.revision += 1;
        if clear_generated {
            self.generated = None;
        }
        self.form_error = None;
        self.run_error = None;
        self.notice = None;
        cx.notify();
    }

    pub fn is_stale(&self) -> bool {
        self.result
            .as_ref()
            .is_some_and(|result| result.revision != self.revision)
    }

    pub fn configuration(&self, cx: &App) -> Result<Geometry, [Option<String>; 4]> {
        let mut errors = [None, None, None, None];
        let values: [Option<u64>; 4] = std::array::from_fn(|i| {
            let value = parse_address(self.fields[i].read(cx).value().trim());
            if value.is_none() {
                errors[i] = Some("请输入有效的无符号整数".into());
            }
            value
        });
        if let Some(size) = values[1]
            && !size.is_power_of_two()
        {
            errors[1] = Some("块大小必须是 2 的幂".into());
        }
        if let Some(ways) = values[2]
            && (ways == 0 || usize::try_from(ways).is_err())
        {
            errors[2] = Some("请输入有效的正整数".into());
        }
        if values[0] == Some(0) {
            errors[0] = Some("容量必须大于 0".into());
        }
        if errors.iter().any(Option::is_some) {
            return Err(errors);
        }
        let [capacity, block_size, ways, seed] = values.map(Option::unwrap);
        Config {
            capacity,
            block_size,
            ways: ways as usize,
            seed,
        }
        .validate()
        .map_err(|error| {
            let index = match error.field {
                ConfigField::Capacity => 0,
                ConfigField::BlockSize => 1,
                ConfigField::Ways => 2,
            };
            errors[index] = Some(error.message.into());
            errors
        })
    }

    fn current_policies(&self, cx: &App) -> (&'static PolicySpec, Option<&'static PolicySpec>) {
        let find = |menu| policies().iter().find(|spec| spec.id == selected(menu, cx));
        (
            find(&self.primary).expect("primary policy selection"),
            find(&self.secondary),
        )
    }

    /// The seed drives the Random policy and the random generator only.
    pub fn uses_seed(&self, cx: &App) -> bool {
        let (left, right) = self.current_policies(cx);
        std::iter::once(left)
            .chain(right)
            .any(|policy| policy.id == "random")
            || (self.source == Source::Generator && self.current_workload(cx).id == "random-hot")
    }

    pub fn uses_aging(&self, cx: &App) -> bool {
        let (left, right) = self.current_policies(cx);
        std::iter::once(left)
            .chain(right)
            .any(|policy| policy.tuning == PolicyTuning::Aging)
    }

    fn aging_options(&self, cx: &App) -> Result<AgingOptions, AgingParameterError> {
        if !self.uses_aging(cx) {
            return Ok(AgingOptions::default());
        }
        let value = |index: usize| {
            self.aging_fields[index]
                .read(cx)
                .value()
                .trim()
                .parse()
                .unwrap_or(f64::NAN)
        };
        let clock = if selected(&self.decay_clock, cx) == "global" {
            DecayClock::GlobalAccesses
        } else {
            DecayClock::SetReplacements
        };
        AgingOptions::new(value(0), value(1), clock)
    }

    pub fn current_workload(&self, cx: &App) -> &'static Workload {
        workloads()
            .iter()
            .find(|spec| spec.id == selected(&self.workload, cx))
            .unwrap()
    }

    fn reset_parameters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.parameters.clear();
        self.parameter_subscriptions.clear();
        let block = self.fields[1].read(cx).value();
        for parameter in self.current_workload(cx).parameters {
            let value = parameter.default.unwrap_or_default();
            let input = match parameter.kind {
                ParameterKind::Choice(choices) => {
                    let select = menu(
                        choices.iter().map(|&choice| (choice, choice)),
                        value,
                        window,
                        cx,
                    );
                    self.parameter_subscriptions.push(
                        cx.subscribe(&select, |this, _, _: &SelectEvent<_>, cx| {
                            this.changed(true, cx)
                        }),
                    );
                    ParameterInput::Choice(select)
                }
                _ => {
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .default_value(value)
                            .placeholder(if parameter.default.is_none() {
                                format!("默认 {} B", block.trim())
                            } else {
                                String::new()
                            })
                    });
                    self.parameter_subscriptions.push(cx.subscribe_in(
                        &input,
                        window,
                        |this, _, event: &InputEvent, window, cx| match event {
                            InputEvent::Change => this.changed(true, cx),
                            InputEvent::PressEnter { .. } => this.run(window, cx),
                            _ => {}
                        },
                    ));
                    ParameterInput::Text(input)
                }
            };
            self.parameters.push(input);
        }
    }

    fn update_block_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.fields[1].read(cx).value();
        for (parameter, input) in self
            .current_workload(cx)
            .parameters
            .iter()
            .zip(&self.parameters)
        {
            if parameter.default.is_none()
                && let ParameterInput::Text(input) = input
            {
                input.update(cx, |input, cx| {
                    input.set_placeholder(format!("默认 {} B", current.trim()), window, cx)
                });
            }
        }
    }

    pub fn set_source(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source != source {
            self.source = source;
            self.changed(false, cx);
        }
    }

    pub fn load_example(&mut self, example: Example, window: &mut Window, cx: &mut Context<Self>) {
        let config = if example.workload.is_some() {
            Config::default()
        } else {
            Config {
                capacity: 8,
                block_size: 4,
                ..Config::default()
            }
        };
        for (field, value) in self.fields.iter().zip([
            config.capacity,
            config.block_size,
            config.ways as u64,
            config.seed,
        ]) {
            field.update(cx, |input, cx| {
                input.set_value(value.to_string(), window, cx)
            });
        }
        let (left, right) = example.policies;
        self.primary
            .update(cx, |state, cx| state.set_selected_value(&left, window, cx));
        self.secondary
            .update(cx, |state, cx| state.set_selected_value(&right, window, cx));
        let aging = AgingOptions::default();
        for (field, value) in self
            .aging_fields
            .iter()
            .zip([aging.strength(), aging.decay()])
        {
            field.update(cx, |input, cx| {
                input.set_value(value.to_string(), window, cx)
            });
        }
        self.decay_clock
            .update(cx, |state, cx| state.set_selected_value(&"set", window, cx));
        self.chart_window.update(cx, |input, cx| {
            input.set_value(example.chart_window.to_string(), window, cx)
        });
        if let Some(id) = example.workload {
            let workload = workloads().iter().find(|spec| spec.id == id).unwrap();
            self.workload.update(cx, |state, cx| {
                state.set_selected_value(&workload.id, window, cx)
            });
            self.source = Source::Generator;
            self.reset_parameters(window, cx);
        } else {
            self.source = Source::Manual;
            self.manual
                .update(cx, |input, cx| input.set_value(example.manual, window, cx));
        }
        self.changed(true, cx);
        // The inputs report their new values in the next effect cycle. Run after
        // that, so the result is not marked stale by the example's own edits.
        cx.defer_in(window, |this, window, cx| this.run(window, cx));
    }

    fn sequence_request(&self, cx: &App) -> Result<SequenceRequest, FormError> {
        let request = match self.source {
            Source::Manual => SequenceRequest::Manual(self.manual.read(cx).value()),
            Source::File => SequenceRequest::Prepared(
                self.imported
                    .clone()
                    .ok_or_else(|| FormError::plain("请先选择序列文件"))?,
            ),
            Source::Generator => match &self.generated {
                Some(sequence) => SequenceRequest::Prepared(sequence.clone()),
                None => SequenceRequest::Generate(
                    self.current_workload(cx),
                    self.parameters
                        .iter()
                        .map(|input| input.value(cx))
                        .collect(),
                ),
            },
        };
        Ok(request)
    }

    pub fn generate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start(false, window, cx);
    }

    pub fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start(true, window, cx);
    }

    fn start(&mut self, run: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Ok(geometry) = self.configuration(cx) else {
            self.run_error = Some("请修正 Cache 配置".into());
            cx.notify();
            return;
        };
        let request = match self.sequence_request(cx) {
            Ok(request) => request,
            Err(error) => {
                self.form_error = Some(error);
                cx.notify();
                return;
            }
        };
        let (left, right) = self.current_policies(cx);
        let aging = if run {
            match self.aging_options(cx) {
                Ok(options) => options,
                Err(error) => {
                    self.run_error = Some(error.to_string());
                    cx.notify();
                    return;
                }
            }
        } else {
            AgingOptions::default()
        };
        let source = self.source;
        let revision = self.revision;
        self.busy = Some(if run {
            "正在推演…"
        } else {
            "正在生成…"
        });
        self.form_error = None;
        self.run_error = None;
        self.notice = None;
        let task = cx.background_spawn(async move {
            let sequence = request.prepare(geometry)?;
            let result = if run {
                let experiment = Experiment::run_with_aging(
                    geometry,
                    Arc::clone(&sequence.addresses),
                    left,
                    right,
                    aging,
                );
                Some(experiment.map(|experiment| DisplayedRun {
                    left: experiment.left.cursor(),
                    right: experiment.right.as_ref().map(Track::cursor),
                    experiment,
                    step: 0,
                    description: sequence.description.clone(),
                    revision,
                }))
            } else {
                None
            };
            Ok::<_, FormError>((sequence, result))
        });
        cx.spawn_in(window, async move |lab, cx| {
            let outcome = task.await;
            let _ = lab.update_in(cx, |this, window, cx| {
                this.busy = None;
                if this.revision == revision {
                    match outcome {
                        Ok((sequence, result)) => {
                            match source {
                                Source::Generator => this.generated = Some(sequence),
                                Source::File => this.imported = Some(sequence),
                                Source::Manual => {}
                            }
                            match result {
                                Some(Ok(result)) => {
                                    this.result = Some(result);
                                    window.focus(&this.focus);
                                    this.timeline = UniformListScrollHandle::new();
                                    this.cache_scroll =
                                        std::array::from_fn(|_| UniformListScrollHandle::new());
                                    this.jump
                                        .update(cx, |input, cx| input.set_value("0", window, cx));
                                }
                                Some(Err(error)) => this.run_error = Some(error.to_string()),
                                None => {}
                            }
                        }
                        Err(error) => this.form_error = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择访存序列".into()),
        });
        self.busy = Some("正在导入…");
        let geometry = self.configuration(cx).ok();
        cx.spawn_in(window, async move |lab, cx| {
            let outcome = match paths.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        cx.background_spawn(async move {
                            let mut sequence = load_file(path)?;
                            if let Some(geometry) = geometry {
                                sequence.summarize(geometry);
                            }
                            Ok(Some(sequence))
                        })
                        .await
                    } else {
                        Ok(None)
                    }
                }
                Ok(Ok(None)) => Ok(None),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = lab.update_in(cx, |this, _, cx| this.finish_import(outcome, cx));
        })
        .detach();
        cx.notify();
    }

    pub fn finish_import(
        &mut self,
        result: Result<Option<Sequence>, String>,
        cx: &mut Context<Self>,
    ) {
        self.busy = None;
        match result {
            Ok(Some(sequence)) => {
                self.imported = Some(sequence);
                self.changed(false, cx);
            }
            Ok(None) => {}
            Err(error) => self.form_error = Some(FormError::plain(error)),
        }
        cx.notify();
    }

    pub fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sequence) = self.generated.clone() else {
            return;
        };
        if self.busy.is_some() {
            return;
        }
        let directory = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let destination = cx.prompt_for_new_path(&directory, Some("cache-workload.txt"));
        self.busy = Some("正在导出…");
        self.notice = None;
        cx.spawn_in(window, async move |lab, cx| {
            let outcome = match destination.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move {
                        save_file(&path, &sequence.addresses).map_err(|error| error.to_string())?;
                        Ok(Some(path))
                    })
                    .await
                }
                Ok(Ok(None)) => Ok(None),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = lab.update_in(cx, |this, _, cx| {
                this.busy = None;
                match outcome {
                    Ok(Some(path)) => this.notice = Some(format!("已导出 {}", path.display())),
                    Ok(None) => {}
                    Err(error) => {
                        this.form_error = Some(FormError::plain(format!("导出失败：{error}")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn jump_to_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(result) = &self.result else {
            return;
        };
        if let Ok(step) = self.jump.read(cx).value().trim().parse::<u32>()
            && step <= result.experiment.len()
        {
            self.seek(step, window, cx);
        } else {
            self.run_error = Some(format!("请输入 0 到 {} 的步号", result.experiment.len()));
            cx.notify();
        }
    }

    pub fn seek(&mut self, step: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(result) = &mut self.result else {
            return;
        };
        let update = result
            .experiment
            .left
            .seek(&mut result.left, step)
            .and_then(|()| {
                if let Some((track, cursor)) =
                    result.experiment.right.as_ref().zip(result.right.as_mut())
                {
                    track.seek(cursor, step)?;
                }
                Ok(())
            });
        match update {
            Ok(()) => {
                result.step = step;
                self.run_error = None;
                self.jump.update(cx, |input, cx| {
                    input.set_value(step.to_string(), window, cx)
                });
                self.timeline
                    .scroll_to_item_strict(step as usize, ScrollStrategy::Center);
                let geometry = result.experiment.geometry;
                let ways = geometry.config().ways;
                for (i, track) in std::iter::once(&result.experiment.left)
                    .chain(result.experiment.right.iter())
                    .enumerate()
                {
                    let index = track.step(step).map_or(0, |record| {
                        let group = if geometry.sets() <= 64 {
                            record.access.set as usize
                        } else {
                            0
                        };
                        group * ways + record.way()
                    });
                    self.cache_scroll[i].scroll_to_item(index, ScrollStrategy::Center);
                }
            }
            Err(error) => self.run_error = Some(error.to_string()),
        }
        // Return keyboard navigation to the workspace after a click or a jump.
        window.focus(&self.focus);
        cx.notify();
    }

    /// Seek to the step `target` picks from the current step and the last step.
    pub fn navigate(
        &mut self,
        target: impl FnOnce(u32, u32) -> Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(result) = &self.result else {
            return;
        };
        if let Some(step) = target(result.step, result.experiment.len()) {
            self.seek(step, window, cx);
        }
    }
}

pub(crate) fn load_file(path: PathBuf) -> Result<Sequence, String> {
    let file =
        File::open(&path).map_err(|error| format!("无法打开 {}：{error}", path.display()))?;
    let addresses = read_sequence(BufReader::new(file)).map_err(|error| error.to_string())?;
    Ok(Sequence::new(
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned(),
        addresses,
    ))
}

fn save_file(path: &Path, addresses: &[u64]) -> std::io::Result<()> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    write_sequence(BufWriter::new(file.as_file_mut()), addresses)?;
    file.persist(path)?;
    Ok(())
}
