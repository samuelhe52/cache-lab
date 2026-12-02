use std::{cell::Cell, rc::Rc};

use cache_core::{Cursor, DecayClock, Experiment, PolicyTuning, Totals, Track};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, input::Input, select::Select};

use crate::model::{
    DisplayedRun, EXAMPLES, FirstStep, Lab, LastStep, NextStep, ParameterInput, PreviousStep,
    RunExperiment, Sequence, Source,
};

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
            .track_focus(&self.focus)
            .key_context("CacheLab")
            .on_action(cx.listener(|this, _: &FirstStep, window, cx| {
                this.navigate(|step, _| (step > 0).then_some(0), window, cx)
            }))
            .on_action(cx.listener(|this, _: &PreviousStep, window, cx| {
                this.navigate(|step, _| step.checked_sub(1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextStep, window, cx| {
                this.navigate(|step, last| (step < last).then_some(step + 1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &LastStep, window, cx| {
                this.navigate(|step, last| (step < last).then_some(last), window, cx)
            }))
            .on_action(cx.listener(|this, _: &RunExperiment, window, cx| this.run(window, cx)))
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
        .rounded(px(6.))
}

fn heading(text: &'static str) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(13.))
        .child(text)
}

fn section(title: &'static str) -> Div {
    column()
        .gap_2()
        .border_t_1()
        .border_color(rgb(LINE))
        .pt_3()
        .child(heading(title))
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
        let config = self.configuration(cx);
        let errors = config.as_ref().err();
        let field = |index: usize, name: &'static str| {
            label(name, Input::new(&self.fields[index]).small()).when_some(
                errors.and_then(|list| list[index].clone()),
                |item, error| item.child(error_text(error)),
            )
        };
        let examples =
            column()
                .gap_2()
                .child(heading("示例"))
                .child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .children(EXAMPLES.iter().map(|&example| {
                            button(
                                example.name,
                                example.name,
                                self.busy.is_none(),
                                false,
                                cx.listener(move |this, _, window, cx| {
                                    this.load_example(example, window, cx);
                                }),
                            )
                        })),
                );
        let cache = section("Cache")
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap_2()
                    .child(field(0, "容量 (B)"))
                    .child(field(1, "块大小 (B)"))
                    .child(field(2, "路数"))
                    .when(self.uses_seed(cx), |grid| grid.child(field(3, "随机种子"))),
            )
            .when_some(config.ok(), |item, geometry| {
                item.child(note(format!(
                    "{} 行 · {} 组 · {}",
                    geometry.lines(),
                    geometry.sets(),
                    geometry.mapping_name()
                )))
            });
        let policies = section("替换策略")
            .child(label("策略", Select::new(&self.primary).small()))
            .child(label("对照策略", Select::new(&self.secondary).small()))
            .when(self.uses_aging(cx), |panel| {
                panel.child(
                    div()
                        .grid()
                        .grid_cols(2)
                        .gap_2()
                        .child(label(
                            "保护量 B（步）",
                            Input::new(&self.aging_fields[0]).small(),
                        ))
                        .child(label(
                            "衰减时间 T",
                            Input::new(&self.aging_fields[1]).small(),
                        ))
                        .child(label("T 的单位", Select::new(&self.decay_clock).small())),
                )
            });
        column()
            .w(px(280.))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .child(
                column()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .gap_3()
                    .child(examples)
                    .child(cache)
                    .child(policies)
                    .child(self.sequence_form(cx)),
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
                        self.busy.unwrap_or("运行  ⌘↩"),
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
            Source::Manual => column().child(Input::new(&self.manual).h(px(72.))),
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
                        .gap_1()
                        .child(button(
                            "generate",
                            "预览",
                            self.busy.is_none(),
                            false,
                            cx.listener(|this, _, window, cx| this.generate(window, cx)),
                        ))
                        .child(button(
                            "export",
                            "导出…",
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
                    if self.imported.is_some() {
                        "换一个文件…"
                    } else {
                        "选择文件…"
                    },
                    self.busy.is_none(),
                    false,
                    cx.listener(|this, _, window, cx| this.import(window, cx)),
                ))
                .when_some(self.imported.as_ref(), |element, sequence| {
                    element.child(self.preview(sequence, cx))
                }),
        };
        section("访问序列")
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
                "{} 次访问 · {} 个块 · {:#X}–{:#X}",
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
            .child(
                div()
                    .id("preview-scroll")
                    .max_h(px(82.))
                    .overflow_y_scroll()
                    .text_size(px(11.))
                    .font_family("Menlo")
                    .text_color(rgb(MUTED))
                    .child(preview),
            )
    }

    fn workspace(&self, cx: &mut Context<Self>) -> Div {
        let content = match self.result.as_ref() {
            Some(result) => self.result_view(result, cx),
            None => column()
                .flex_1()
                .justify_center()
                .items_center()
                .child(note("选一个示例，或配置好后点「运行」")),
        };
        column()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_3()
            .gap_3()
            .when(self.is_stale(), |workspace| {
                workspace.child(
                    row()
                        .flex_shrink_0()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .rounded(px(6.))
                        .bg(rgb(AMBER_WASH))
                        .text_color(rgb(AMBER))
                        .child(div().flex_1().child("输入已修改，下方仍是上一次的结果"))
                        .child(button(
                            "rerun",
                            "重新运行",
                            self.busy.is_none(),
                            false,
                            cx.listener(|this, _, window, cx| this.run(window, cx)),
                        )),
                )
            })
            .when_some(self.run_error.clone(), |element, error| {
                element.child(error_text(error))
            })
            .child(content)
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
        row()
            .flex_shrink_0()
            .flex_wrap()
            .gap_1()
            .child(self.goto_button("first", "开头", (step > 0).then_some(0), cx))
            .child(self.goto_button("prev", "← 上一步", step.checked_sub(1), cx))
            .child(self.goto_button("next", "下一步 →", (step < last).then_some(step + 1), cx))
            .child(self.goto_button("last", "末尾", (step < last).then_some(last), cx))
            .child(
                row()
                    .ml_2()
                    .gap_1()
                    .child(div().w(px(84.)).child(Input::new(&self.jump).small()))
                    .child(note(format!("/ {last}")))
                    .child(button(
                        "jump",
                        "跳转",
                        true,
                        false,
                        cx.listener(|this, _, window, cx| this.jump_to_input(window, cx)),
                    )),
            )
            .when(experiment.right.is_some(), |container| {
                container
                    .child(div().w(px(1.)).h(px(20.)).mx_2().bg(rgb(LINE)))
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
                        row.child(note("两边淘汰完全相同"))
                    })
            })
            .child(div().flex_1())
            .child(note(result.description.clone()))
    }

    fn timeline(&self, result: &DisplayedRun, cx: &mut Context<Self>) -> Div {
        let step = result.step;
        let address = result
            .experiment
            .left
            .step(step)
            .map(|record| record.access.address);
        let compare = result.experiment.right.is_some();
        surface()
            .w(px(if compare { 196. } else { 180. }))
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
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("第 {step} 步")),
                            )
                            .when_some(address, |entry, address| {
                                entry.child(
                                    div()
                                        .font_family("Menlo")
                                        .truncate()
                                        .child(format!("{address:#X}")),
                                )
                            }),
                    )
                    .when_some(address, |entry, address| {
                        let parts = result.experiment.geometry.split(address);
                        entry.child(
                            div()
                                .grid()
                                .grid_cols(2)
                                .gap_x_2()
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
                    .when(address.is_none(), |entry| entry.child(note("Cache 为空"))),
            )
            .child(
                uniform_list(
                    "steps",
                    result.experiment.len() as usize + 1,
                    cx.processor(move |lab, range: std::ops::Range<usize>, _, cx| {
                        let Some(result) = &lab.result else {
                            return Vec::new();
                        };
                        let tracks: Vec<_> = std::iter::once(&result.experiment.left)
                            .chain(result.experiment.right.as_ref())
                            .collect();
                        range
                            .map(|index| {
                                let step = index as u32;
                                let current = step == result.step;
                                let records: Vec<_> =
                                    tracks.iter().filter_map(|track| track.step(step)).collect();
                                let address = records.first().map_or_else(
                                    || "—".into(),
                                    |record| format!("{:#X}", record.access.address),
                                );
                                let differs = records.len() == 2
                                    && records[0].is_hit() != records[1].is_hit();
                                row()
                                    .id(index)
                                    .debug_selector(|| format!("step-{step}"))
                                    .w_full()
                                    .h(px(24.))
                                    .px_2()
                                    .gap_2()
                                    .bg(rgb(if current {
                                        BLUE_WASH
                                    } else if differs {
                                        AMBER_WASH
                                    } else {
                                        PANEL
                                    }))
                                    .text_color(rgb(if current { BLUE } else { INK }))
                                    .cursor_pointer()
                                    .hover(|style| style.bg(rgb(BLUE_WASH)))
                                    .on_click(cx.listener(move |lab, _, window, cx| {
                                        lab.seek(step, window, cx)
                                    }))
                                    .text_size(px(11.))
                                    .font_family("Menlo")
                                    .child(
                                        div()
                                            .w(px(48.))
                                            .flex_shrink_0()
                                            .text_color(rgb(MUTED))
                                            .child(format!("{step}")),
                                    )
                                    .child(div().flex_1().min_w_0().truncate().child(address))
                                    .children(
                                        records
                                            .iter()
                                            .enumerate()
                                            .map(|(side, record)| outcome(record.is_hit(), side)),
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
        let many_sets = result.experiment.geometry.sets() > 64;
        let groups: Vec<u64> = if many_sets {
            cursor.recent_groups().to_vec()
        } else {
            (0..result.experiment.geometry.sets()).collect()
        };
        let ways = result.experiment.geometry.config().ways;
        let count = groups.len() * ways;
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
                            .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(track.policy().name),
                            )
                            .when(track.policy().tuning == PolicyTuning::Aging, |title| {
                                let options = track.aging_options();
                                let clock = match options.clock() {
                                    DecayClock::GlobalAccesses => "全局访问",
                                    DecayClock::SetReplacements => "本组替换",
                                };
                                title.child(note(format!(
                                    "B={} · T={} 次{clock}",
                                    options.strength(),
                                    options.decay(),
                                )))
                            }),
                    )
                    .child(statistics(
                        if step == 0 { "开始" } else { "至今" },
                        track.totals_at(step),
                        color,
                    ))
                    .child(statistics("全程", track.final_totals(), color))
                    .child(
                        row()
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
                        Some(record) => format!("缺失 · 填入空的第 {} 路", record.way()),
                        None => "尚未访问".into(),
                    }))
                    .when_some(
                        record.filter(|record| record.evicted_block().is_some()),
                        |panel, record| panel.child(note(record.reason.to_string())),
                    ),
            )
            .when(many_sets, |panel| {
                panel.child(note("组数超过 64，只显示当前及最近访问的组").px_3().pt_2())
            })
            .child(cache_row_header())
            .when(count == 0, |panel| {
                panel.child(note("还没有访问过的组").px_3().py_2())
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
                                cache_row(
                                    if way == 0 {
                                        group.to_string()
                                    } else {
                                        String::new()
                                    },
                                    way.to_string(),
                                    if state.block.is_some() { "1" } else { "0" },
                                    block,
                                    state.metadata,
                                )
                                .when(way + 1 == ways, |row| row.border_color(rgb(0xC9CFDA)))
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
        let legend = std::iter::once(&experiment.left)
            .chain(experiment.right.as_ref())
            .enumerate()
            .map(|(side, track)| {
                row()
                    .gap_1()
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(rgb([BLUE, TEAL][side])),
                    )
                    .child(note(track.policy().name))
            });
        surface()
            .gap_2()
            .p_2()
            .flex_shrink_0()
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(heading("命中率"))
                    .child(note("每"))
                    .child(
                        div()
                            .w(px(74.))
                            .child(Input::new(&self.chart_window).small()),
                    )
                    .child(note("步统计一次"))
                    .child(div().flex_1())
                    .children(legend),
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
                panel.child(error_text("请输入 1 到 1,000,000 之间的整数"))
            })
    }
}

/// A filled square for a hit and a hollow one for a miss, in the side's color.
fn outcome(hit: bool, side: usize) -> Div {
    let color = [BLUE, TEAL][side];
    let mark = div()
        .size(px(8.))
        .flex_shrink_0()
        .rounded(px(2.))
        .border_1()
        .border_color(rgb(color));
    if hit { mark.bg(rgb(color)) } else { mark }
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
    let metadata = if metadata.is_empty() {
        "—".into()
    } else {
        metadata
    };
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
        .child(div().w(px(96.)).truncate().child(metadata))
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
