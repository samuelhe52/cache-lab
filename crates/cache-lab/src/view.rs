use std::{cell::Cell, rc::Rc};

use cache_core::{Cursor, DecayClock, Experiment, PolicyTuning, Totals, Track};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, input::Input, select::Select};

use crate::model::{DisplayedRun, EXAMPLES, Lab, ParameterInput, Sequence, Source};

const BACKGROUND: u32 = 0xEFF1F5;
const PANEL: u32 = 0xFFFFFF;
const LINE: u32 = 0xE1E5ED;
const INK: u32 = 0x182439;
const MUTED: u32 = 0x55627A;
const BLUE: u32 = 0x2C53BF;
const TEAL: u32 = 0x007C72;
const BLUE_WASH: u32 = 0xEAF0FF;
const TEAL_WASH: u32 = 0xE5F5F2;
const ERROR: u32 = 0xA63030;
const AMBER: u32 = 0x885414;
const AMBER_WASH: u32 = 0xFFF1D9;

impl Render for Lab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .min_h_0()
            .flex()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(INK))
            .text_size(px(13.))
            .child(self.sidebar(cx))
            .child(self.workspace(cx))
    }
}

fn column() -> Div {
    div().flex().flex_col().min_w_0()
}

fn row() -> Div {
    div().flex().items_center().min_w_0()
}

fn surface() -> Div {
    column()
        .bg(rgb(PANEL))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(10.))
}

fn heading(text: &'static str) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .child(text)
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn error_text(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(ERROR))
        .child(text.into())
}

fn label(text: &'static str, entry: impl IntoElement) -> Div {
    column().gap_1().flex_1().child(note(text)).child(entry)
}

fn button(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    enabled: bool,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let control = div()
        .debug_selector(|| id.to_string())
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px_2()
        .flex_shrink_0()
        .whitespace_nowrap()
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(if active { BLUE } else { LINE }))
        .bg(rgb(if active { BLUE } else { PANEL }))
        .text_color(rgb(if active { PANEL } else { INK }))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(title.into());
    if enabled {
        control
            .cursor_pointer()
            .hover(|style| style.bg(rgb(if active { 0x2546A5 } else { BLUE_WASH })))
            .on_click(on_click)
    } else {
        control.opacity(0.48)
    }
}

impl Lab {
    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tuning = self.policy_tuning(cx);
        let config = self.configuration(cx);
        let errors = config.as_ref().err();
        let fields = ["容量 (B)", "块大小 (B)", "路数", "随机种子"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                label(name, Input::new(&self.fields[index]).small()).when_some(
                    errors.and_then(|list| list[index].clone()),
                    |item, error| item.child(error_text(error)),
                )
            })
            .collect::<Vec<_>>();
        let mut fields = fields.into_iter();
        column()
            .w(px(294.))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .child(
                column()
                    .px_4()
                    .py_4()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child("Cache Lab"),
                    )
                    .child(note("单级 Cache 替换策略实验器")),
            )
            .child(
                column()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_4()
                    .child(
                        column()
                            .gap_2()
                            .child(heading("Cache 配置"))
                            .child(
                                row()
                                    .items_start()
                                    .gap_2()
                                    .child(fields.next().unwrap())
                                    .child(fields.next().unwrap()),
                            )
                            .child(
                                row()
                                    .items_start()
                                    .gap_2()
                                    .child(fields.next().unwrap())
                                    .child(fields.next().unwrap()),
                            )
                            .when_some(config.ok(), |item, geometry| {
                                let config = geometry.config();
                                item.child(note(format!(
                                    "{} B / {} B = {} 行，{} 路 → {} 组（{}）",
                                    config.capacity,
                                    config.block_size,
                                    geometry.lines(),
                                    config.ways,
                                    geometry.sets(),
                                    geometry.mapping_name()
                                )))
                            }),
                    )
                    .child(
                        column()
                            .gap_2()
                            .border_t_1()
                            .border_color(rgb(LINE))
                            .pt_3()
                            .child(heading("替换策略"))
                            .child(label("策略 A", Select::new(&self.primary).small()))
                            .child(label("策略 B", Select::new(&self.secondary).small()))
                            .when(tuning != PolicyTuning::None, |panel| {
                                panel.child(label(
                                    "温度 τ（访问次数）",
                                    Input::new(&self.aging_fields[0]).small(),
                                ))
                            })
                            .when(tuning == PolicyTuning::Aging, |panel| {
                                panel
                                    .child(label(
                                        "保护衰减时钟",
                                        Select::new(&self.decay_clock).small(),
                                    ))
                                    .child(
                                        row()
                                            .gap_2()
                                            .child(label(
                                                "衰减时间 T",
                                                Input::new(&self.aging_fields[1]).small(),
                                            ))
                                            .child(label(
                                                "保护强度 β",
                                                Input::new(&self.aging_fields[2]).small(),
                                            )),
                                    )
                            }),
                    )
                    .child(self.sequence_form(cx))
                    .child(
                        column()
                            .gap_2()
                            .border_t_1()
                            .border_color(rgb(LINE))
                            .pt_3()
                            .child(heading("示例"))
                            .child(row().flex_wrap().gap_1().children(EXAMPLES.iter().map(
                                |&example| {
                                    button(
                                        example.name,
                                        example.name,
                                        true,
                                        false,
                                        cx.listener(move |this, _, window, cx| {
                                            this.load_example(example, window, cx);
                                        }),
                                    )
                                },
                            ))),
                    ),
            )
            .child(
                column()
                    .px_4()
                    .py_3()
                    .gap_1()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(button(
                        "run",
                        self.busy.unwrap_or("运行"),
                        self.busy.is_none(),
                        true,
                        cx.listener(|this, _, window, cx| this.run(window, cx)),
                    ))
                    .when_some(self.notice.clone(), |element, message| {
                        element.child(note(message))
                    }),
            )
    }

    fn sequence_form(&self, cx: &mut Context<Self>) -> Div {
        let variants = [
            (Source::Manual, "手动输入"),
            (Source::Generator, "生成器"),
            (Source::File, "导入文件"),
        ];
        let parameters = self.current_workload(cx).parameters;
        let error = self.form_error.as_ref();
        let contents = match self.source {
            Source::Manual => column()
                .gap_1()
                .child(Input::new(&self.manual).h(px(72.)))
                .child(note("空格、换行或逗号分隔，支持 0x 十六进制")),
            Source::Generator => column()
                .gap_2()
                .child(Select::new(&self.workload).small())
                .child(div().grid().grid_cols(2).gap_2().children(
                    self.parameters.iter().zip(parameters).enumerate().map(
                        |(index, (input, parameter))| {
                            let entry = match input {
                                ParameterInput::Text(input) => {
                                    Input::new(input).small().into_any_element()
                                }
                                ParameterInput::Choice(menu) => {
                                    Select::new(menu).small().into_any_element()
                                }
                            };
                            label(parameter.name, entry).when_some(
                                error.filter(|error| error.parameter == Some(index)),
                                |element, error| element.child(error_text(error.message.clone())),
                            )
                        },
                    ),
                ))
                .child(
                    row()
                        .gap_2()
                        .child(button(
                            "generate",
                            "生成预览",
                            self.busy.is_none(),
                            false,
                            cx.listener(|this, _, window, cx| this.generate(window, cx)),
                        ))
                        .child(button(
                            "export",
                            "导出文本…",
                            self.busy.is_none() && self.generated.is_some(),
                            false,
                            cx.listener(|this, _, window, cx| this.export(window, cx)),
                        )),
                )
                .when_some(self.generated.as_ref(), |element, sequence| {
                    element.child(self.preview(sequence, cx))
                }),
            Source::File => column()
                .gap_2()
                .child(button(
                    "import",
                    "选择文本文件…",
                    self.busy.is_none(),
                    false,
                    cx.listener(|this, _, window, cx| this.import(window, cx)),
                ))
                .when_some(self.imported.as_ref(), |element, sequence| {
                    element.child(self.preview(sequence, cx))
                }),
        };
        column()
            .gap_2()
            .border_t_1()
            .border_color(rgb(LINE))
            .pt_3()
            .child(heading("访问序列"))
            .child(row().gap_1().children(variants.map(|(source, label)| {
                button(
                    label,
                    label,
                    true,
                    self.source == source,
                    cx.listener(move |this, _, _, cx| this.set_source(source, cx)),
                )
            })))
            .child(contents)
            .when_some(
                error.filter(|error| error.parameter.is_none()),
                |element, error| element.child(error_text(error.message.clone())),
            )
    }

    fn preview(&self, sequence: &Sequence, cx: &App) -> Div {
        let block_size = self
            .configuration(cx)
            .ok()
            .map(|geometry| geometry.config().block_size);
        let summary = if let Some((size, summary)) = sequence.summary
            && Some(size) == block_size
        {
            format!(
                "{} 次访问 · {} 个不同块\n{:#X}–{:#X}",
                summary.accesses, summary.blocks, summary.minimum, summary.maximum
            )
        } else {
            format!("{} 次访问", sequence.addresses.len())
        };
        let count = sequence.addresses.len().min(200);
        let preview = sequence.addresses[..count]
            .iter()
            .map(|address| format!("{address:#X}"))
            .collect::<Vec<_>>()
            .join("  ");
        column()
            .gap_1()
            .p_2()
            .bg(rgb(BACKGROUND))
            .rounded(px(5.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(sequence.description.clone()),
            )
            .child(note(summary))
            .child(note(format!("前 {count} 个地址")))
            .child(
                div()
                    .id("preview-scroll")
                    .max_h(px(82.))
                    .overflow_y_scroll()
                    .text_size(px(11.))
                    .font_family("Menlo")
                    .child(preview),
            )
    }

    fn workspace(&self, cx: &mut Context<Self>) -> Div {
        let result = self.result.as_ref();
        let stale = self.is_stale();
        let status = match (stale, result) {
            (true, _) => "结果已过期",
            (false, Some(_)) => "运行完成",
            (false, None) => "待运行",
        };
        column()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_4()
            .gap_3()
            .child(
                row()
                    .flex_shrink_0()
                    .justify_between()
                    .gap_3()
                    .child(
                        column()
                            .child(
                                div()
                                    .text_size(px(23.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("实验轨迹"),
                            )
                            .when_some(result, |element, result| {
                                element.child(note(format!(
                                    "{} · {} 次访问 · {:.1} ms",
                                    result.description,
                                    result.experiment.len(),
                                    result.elapsed.as_secs_f64() * 1000.0
                                )))
                            }),
                    )
                    .child(
                        div()
                            .rounded(px(4.))
                            .px_2()
                            .py_1()
                            .bg(rgb(if stale { AMBER_WASH } else { PANEL }))
                            .text_color(rgb(if stale { AMBER } else { MUTED }))
                            .font_weight(FontWeight::MEDIUM)
                            .child(status),
                    ),
            )
            .when_some(self.run_error.clone(), |element, error| {
                element.child(error_text(error))
            })
            .child(match result {
                Some(result) => self.result_view(result, cx),
                None => surface()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("运行一次实验开始推演"),
                    )
                    .child(note("使用当前配置，或从左侧载入一个示例。")),
            })
    }

    fn result_view(&self, result: &DisplayedRun, cx: &mut Context<Self>) -> Div {
        let sides = [(&result.experiment.left, &result.left, 0)]
            .into_iter()
            .chain(
                result
                    .experiment
                    .right
                    .as_ref()
                    .zip(result.right.as_ref())
                    .map(|(track, cursor)| (track, cursor, 1)),
            );
        column()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(self.navigation(result, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(self.timeline(result, cx))
                    .children(
                        sides.map(|(track, cursor, side)| {
                            self.track(result, track, cursor, side, cx)
                        }),
                    ),
            )
            .child(self.chart(result, cx))
    }

    fn goto_button(
        &self,
        id: impl Into<ElementId>,
        label: &'static str,
        step: Option<u32>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        button(
            id,
            label,
            step.is_some(),
            false,
            cx.listener(move |this, _, window, cx| {
                if let Some(step) = step {
                    this.seek(step, window, cx);
                }
            }),
        )
    }

    fn navigation(&self, result: &DisplayedRun, cx: &mut Context<Self>) -> Div {
        let experiment = &result.experiment;
        let step = result.step;
        let last = experiment.len();
        surface()
            .p_2()
            .gap_2()
            .flex_shrink_0()
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(self.goto_button("first", "开头", (step > 0).then_some(0), cx))
                    .child(self.goto_button("prev", "上一步", step.checked_sub(1), cx))
                    .child(self.goto_button(
                        "next",
                        "下一步",
                        (step < last).then_some(step + 1),
                        cx,
                    ))
                    .child(self.goto_button("last", "末尾", (step < last).then_some(last), cx))
                    .child(
                        div()
                            .ml_2()
                            .w(px(84.))
                            .child(Input::new(&self.jump).small()),
                    )
                    .child(button(
                        "jump",
                        "跳转",
                        true,
                        false,
                        cx.listener(|this, _, window, cx| this.jump_to_input(window, cx)),
                    ))
                    .child(note(format!("共 {last} 步"))),
            )
            .when(experiment.right.is_some(), |container| {
                container.child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .child(self.goto_button(
                            "eviction-diff",
                            "首次淘汰分歧",
                            experiment.first_eviction_difference,
                            cx,
                        ))
                        .child(self.goto_button(
                            "prev-hit-diff",
                            "上一处命中差异",
                            experiment.previous_hit_difference(step),
                            cx,
                        ))
                        .child(self.goto_button(
                            "next-hit-diff",
                            "下一处命中差异",
                            experiment.next_hit_difference(step),
                            cx,
                        ))
                        .when(experiment.first_eviction_difference.is_none(), |row| {
                            row.child(note("无淘汰分歧"))
                        }),
                )
            })
    }

    fn timeline(&self, result: &DisplayedRun, cx: &mut Context<Self>) -> Div {
        let step = result.step;
        let start = step.saturating_sub(20);
        let end = (step + 20).min(result.experiment.len());
        let address = result
            .experiment
            .left
            .step(step)
            .map(|record| record.access.address);
        surface()
            .w(px(174.))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .child(
                column()
                    .p_3()
                    .gap_1()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(heading("访问序列"))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("第 {step} 步")),
                    )
                    .when_some(address, |entry, address| {
                        let parts = result.experiment.geometry.split(address);
                        entry
                            .child(
                                div()
                                    .font_family("Menlo")
                                    .text_size(px(13.))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(format!("{address:#X}")),
                            )
                            .child(
                                div()
                                    .grid()
                                    .grid_cols(2)
                                    .gap_1()
                                    .text_size(px(12.))
                                    .child(note("块号"))
                                    .child(div().truncate().child(format!("{}", parts.block)))
                                    .child(note("组号"))
                                    .child(div().truncate().child(format!("{}", parts.set)))
                                    .child(note("Tag"))
                                    .child(div().truncate().child(format!("{:#X}", parts.tag)))
                                    .child(note("偏移"))
                                    .child(div().truncate().child(format!("{}", parts.offset))),
                            )
                    })
                    .when(address.is_none(), |entry| {
                        entry.child(note("初始状态 · Cache 为空"))
                    }),
            )
            .child(
                uniform_list(
                    "steps",
                    (end - start + 1) as usize,
                    cx.processor(move |lab, range: std::ops::Range<usize>, _, cx| {
                        let Some(result) = &lab.result else {
                            return Vec::new();
                        };
                        range
                            .map(|index| {
                                let step = start + index as u32;
                                let current = step == result.step;
                                let address = result.experiment.left.step(step).map_or_else(
                                    || "初始状态".into(),
                                    |record| format!("{:#X}", record.access.address),
                                );
                                row()
                                    .id(step as usize)
                                    .debug_selector(|| format!("step-{step}"))
                                    .h(px(27.))
                                    .px_2()
                                    .gap_2()
                                    .bg(rgb(if current { BLUE_WASH } else { PANEL }))
                                    .text_color(rgb(if current { BLUE } else { INK }))
                                    .cursor_pointer()
                                    .hover(|style| style.bg(rgb(BLUE_WASH)))
                                    .on_click(cx.listener(move |lab, _, window, cx| {
                                        lab.seek(step, window, cx)
                                    }))
                                    .child(
                                        div()
                                            .w(px(55.))
                                            .flex_shrink_0()
                                            .text_size(px(11.))
                                            .font_family("Menlo")
                                            .child(format!("{step}")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_family("Menlo")
                                            .truncate()
                                            .child(address),
                                    )
                            })
                            .collect()
                    }),
                )
                .track_scroll(self.timeline.clone())
                .flex_1()
                .min_h_0(),
            )
    }

    fn track(
        &self,
        result: &DisplayedRun,
        track: &Track,
        cursor: &Cursor,
        side: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let step = result.step;
        let record = track.step(step);
        let color = [BLUE, TEAL][side];
        let light = [BLUE_WASH, TEAL_WASH][side];
        let key = |label| (label, side);
        let groups: Vec<u64> = if result.experiment.geometry.sets() > 64 {
            cursor.recent_groups().to_vec()
        } else {
            (0..result.experiment.geometry.sets()).collect()
        };
        let ways = result.experiment.geometry.config().ways;
        let count = groups.len() * ways;
        let group_note = if result.experiment.geometry.sets() > 64 {
            "当前及最近访问的组"
        } else {
            "按组与路排列"
        };
        surface()
            .flex_1()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .child(
                column()
                    .p_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(
                        row()
                            .gap_2()
                            .child(
                                div()
                                    .px_1()
                                    .rounded(px(3.))
                                    .bg(rgb(light))
                                    .text_color(rgb(color))
                                    .child(["A", "B"][side]),
                            )
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(track.policy().name),
                            ),
                    )
                    .when(track.policy().tuning != PolicyTuning::None, |panel| {
                        let options = track.aging_options();
                        let text = if track.policy().tuning == PolicyTuning::Aging {
                            let clock = match options.clock() {
                                DecayClock::GlobalAccesses => "全局访问",
                                DecayClock::SetReplacements => "组内替换",
                            };
                            format!(
                                "τ={} · T={} · β={} · {clock}",
                                options.tau(),
                                options.decay(),
                                options.beta()
                            )
                        } else {
                            format!("τ={}", options.tau())
                        };
                        panel.child(note(text))
                    })
                    .child(statistics("当前", track.totals_at(step), color))
                    .child(statistics("最终", track.final_totals(), color))
                    .child(
                        row()
                            .flex_wrap()
                            .gap_1()
                            .child(self.goto_button(
                                key("prev-miss"),
                                "上一次缺失",
                                track.previous_miss(step),
                                cx,
                            ))
                            .child(self.goto_button(
                                key("next-miss"),
                                "下一次缺失",
                                track.next_miss(step),
                                cx,
                            )),
                    ),
            )
            .child(
                column()
                    .px_3()
                    .py_2()
                    .gap_1()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(match record {
                        Some(record) if record.is_hit() => format!("命中 · 第 {} 路", record.way()),
                        Some(record) if record.evicted_block().is_some() => format!(
                            "缺失 · 第 {} 路淘汰块 {}",
                            record.way(),
                            record.evicted_block().unwrap()
                        ),
                        Some(record) => format!("缺失 · 填入第 {} 路", record.way()),
                        None => "等待第一次访问".into(),
                    }))
                    .child(note(
                        record
                            .map_or("所有路均无效", |record| record.reason.as_ref())
                            .to_owned(),
                    )),
            )
            .child(
                row()
                    .justify_between()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .child(heading("Cache 状态"))
                    .child(note(group_note)),
            )
            .child(cache_row_header())
            .when(count == 0, |panel| {
                panel.child(note("当前没有访问过的组").px_3().py_2())
            })
            .child(
                uniform_list(
                    key("ways"),
                    count,
                    cx.processor(move |lab, range: std::ops::Range<usize>, _, _| {
                        let Some(result) = &lab.result else {
                            return Vec::new();
                        };
                        let (track, cursor) = if side == 0 {
                            (&result.experiment.left, &result.left)
                        } else {
                            let Some(pair) =
                                result.experiment.right.as_ref().zip(result.right.as_ref())
                            else {
                                return Vec::new();
                            };
                            pair
                        };
                        let record = track.step(result.step);
                        range
                            .map(|index| {
                                let group = groups[index / ways];
                                let way = index % ways;
                                let current =
                                    record.is_some_and(|record| record.access.set == group);
                                let target =
                                    current && record.is_some_and(|record| record.way() == way);
                                let state = cursor.way(group, way);
                                let block = match (
                                    state.block,
                                    record
                                        .filter(|_| target)
                                        .and_then(|record| record.evicted_block()),
                                ) {
                                    (Some(new), Some(old)) => format!("{old} → {new}"),
                                    (Some(block), _) => block.to_string(),
                                    _ => "—".into(),
                                };
                                let meta = if state.metadata.is_empty() {
                                    "—".into()
                                } else {
                                    state.metadata
                                };
                                cache_row(
                                    group.to_string(),
                                    way.to_string(),
                                    if state.block.is_some() { "1" } else { "0" },
                                    block,
                                    meta,
                                )
                                .bg(rgb(if target {
                                    light
                                } else if current {
                                    0xF3F5FA
                                } else {
                                    PANEL
                                }))
                                .text_color(rgb(if target { color } else { INK }))
                                .when(target, |row| row.font_weight(FontWeight::SEMIBOLD))
                            })
                            .collect()
                    }),
                )
                .track_scroll(self.cache_scroll[side].clone())
                .flex_1()
                .min_h_0(),
            )
    }

    fn chart(&self, result: &DisplayedRun, cx: &mut Context<Self>) -> Div {
        let experiment = &result.experiment;
        let last = experiment.len();
        let window_size = self
            .chart_window
            .read(cx)
            .value()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|size| (1..=1_000_000).contains(size));
        let bounds = Rc::new(Cell::<Bounds<Pixels>>::default());
        let plot = window_size.map(|width| {
            let left = chart_points(experiment, &experiment.left, width);
            let right = experiment
                .right
                .as_ref()
                .map(|track| chart_points(experiment, track, width));
            let hitbox = bounds.clone();
            let step = result.step;
            canvas(
                move |bounds, _, _| {
                    hitbox.set(bounds);
                },
                move |bounds, _, window, _| {
                    for ratio in [0., 0.5, 1.] {
                        let origin = point(
                            bounds.left(),
                            bounds.top() + (bounds.size.height - px(1.)) * ratio,
                        );
                        window.paint_quad(fill(
                            Bounds::new(origin, size(bounds.size.width, px(1.))),
                            rgb(LINE),
                        ));
                    }
                    if step > 0 {
                        let x = bounds.left() + bounds.size.width * (step as f32 / last as f32);
                        window.paint_quad(fill(
                            Bounds::new(
                                point(x - px(0.5), bounds.top()),
                                size(px(1.), bounds.size.height),
                            ),
                            rgb(0xA0AAC0),
                        ));
                    }
                    draw_points(&left, bounds, BLUE, window);
                    if let Some(right) = &right {
                        draw_points(right, bounds, TEAL, window);
                    }
                },
            )
            .size_full()
        });
        surface()
            .gap_2()
            .p_2()
            .flex_shrink_0()
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(heading("窗口命中率"))
                    .child(note("窗口步数"))
                    .child(
                        div()
                            .w(px(74.))
                            .child(Input::new(&self.chart_window).small()),
                    )
                    .child(div().text_color(rgb(BLUE)).child("● A"))
                    .when(experiment.right.is_some(), |row| {
                        row.child(div().text_color(rgb(TEAL)).child("● B"))
                    })
                    .child(note("点击曲线跳转")),
            )
            .when_some(plot, |panel, plot| {
                panel.child(
                    div()
                        .flex()
                        .gap_2()
                        .h(px(52.))
                        .child(
                            column()
                                .justify_between()
                                .w(px(32.))
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .text_right()
                                .text_size(px(10.))
                                .text_color(rgb(MUTED))
                                .child("100%")
                                .child("0%"),
                        )
                        .child(
                            div()
                                .id("hit-rate-chart")
                                .debug_selector(|| "hit-rate-chart".into())
                                .flex_1()
                                .cursor_pointer()
                                .overflow_hidden()
                                .on_click(cx.listener(
                                    move |lab, event: &ClickEvent, window, cx| {
                                        let geometry = bounds.get();
                                        let width = f32::from(geometry.size.width);
                                        if width > 0. {
                                            let ratio =
                                                (f32::from(event.position().x - geometry.left())
                                                    / width)
                                                    .clamp(0., 1.);
                                            lab.seek(
                                                (ratio * last as f32).round() as u32,
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                ))
                                .child(plot),
                        ),
                )
            })
            .when(window_size.is_none(), |panel| {
                panel.child(error_text("窗口步数须为 1 到 1,000,000 的整数"))
            })
    }
}

fn statistics(label: &'static str, totals: Totals, color: u32) -> Div {
    let rate = totals
        .hit_rate()
        .map_or_else(|| "—".into(), |value| format!("{:.1}%", value * 100.));
    row()
        .justify_between()
        .gap_2()
        .flex_wrap()
        .child(note(format!(
            "{label} · {} 次 / {} 命中 / {} 缺失",
            totals.accesses(),
            totals.hits,
            totals.misses
        )))
        .child(
            div()
                .text_color(rgb(color))
                .font_weight(FontWeight::SEMIBOLD)
                .child(rate),
        )
}

fn cache_row(group: String, way: String, valid: &str, block: String, metadata: String) -> Div {
    row()
        .w_full()
        .h(px(24.))
        .px_3()
        .gap_1()
        .border_b_1()
        .border_color(rgb(LINE))
        .text_size(px(11.))
        .child(div().w(px(34.)).truncate().child(group))
        .child(div().w(px(34.)).truncate().child(way))
        .child(div().w(px(32.)).truncate().child(valid.to_owned()))
        .child(div().flex_1().min_w_0().truncate().child(block))
        .child(div().w(px(60.)).truncate().child(metadata))
}

fn cache_row_header() -> Div {
    cache_row(
        "组".into(),
        "路".into(),
        "有效",
        "块号".into(),
        "策略状态".into(),
    )
    .text_color(rgb(MUTED))
    .bg(rgb(BACKGROUND))
    .flex_shrink_0()
}

fn chart_points(experiment: &Experiment, track: &Track, width: u32) -> Vec<(f32, f32)> {
    let last = experiment.len();
    let windows = last.div_ceil(width);
    let displayed = windows.min(600);
    (0..displayed)
        .map(|sample| {
            let index = if displayed == 1 {
                0
            } else {
                sample * (windows - 1) / (displayed - 1)
            };
            let start = index * width;
            let end = (start + width).min(last);
            let hits = track.totals_at(end).hits - track.totals_at(start).hits;
            (end as f32 / last as f32, hits as f32 / (end - start) as f32)
        })
        .collect()
}

fn draw_points(points: &[(f32, f32)], bounds: Bounds<Pixels>, color: u32, window: &mut Window) {
    let mut path = PathBuilder::stroke(px(1.6));
    let at = |x, rate: f32| {
        point(
            bounds.left() + bounds.size.width * x,
            bounds.top() + px(1.) + (bounds.size.height - px(2.)) * (1. - rate),
        )
    };
    if let Some(&(_, first)) = points.first() {
        path.move_to(at(0., first));
        for &(x, rate) in points {
            path.line_to(at(x, rate));
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(color));
    }
}
