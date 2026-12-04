use std::{fs, io::BufReader};

use cache_core::read_sequence;
use gpui::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use gpui_component::{Root, input::InputState};

#[cfg(feature = "test-policies")]
use crate::model::selected;
use crate::model::{EXAMPLES, Lab, ParameterInput, Source};

fn open(cx: &mut TestAppContext) -> (Entity<Lab>, VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::model::bind_keys(cx);
    });
    let mut lab = None;
    let window = cx.add_window(|window, cx| {
        let entity = cx.new(|cx| Lab::new(window, cx));
        lab = Some(entity.clone());
        Root::new(entity, window, cx)
    });
    let visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_resize(size(px(1280.), px(850.)));
    visual.run_until_parked();
    (lab.unwrap(), visual)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn input(cx: &mut VisualTestContext, state: &Entity<InputState>, text: &str) {
    cx.update(|window, cx| {
        state.update(cx, |input, cx| {
            input.set_value(text.to_owned(), window, cx);
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn navigation_and_stale_results(cx: &mut TestAppContext) {
    let (lab, mut cx) = open(cx);
    click(&mut cx, EXAMPLES[0].name);
    click(&mut cx, "run");
    cx.read(|cx| {
        let lab = lab.read(cx);
        let result = lab.result.as_ref().unwrap();
        assert_eq!(result.step, 0);
        assert!(result.left.way(0, 0).block.is_none());
        assert_eq!(result.experiment.geometry.config().capacity, 8);
        assert_eq!(result.experiment.left.final_totals().hits, 1);
        assert_eq!(
            result
                .experiment
                .right
                .as_ref()
                .unwrap()
                .final_totals()
                .hits,
            2
        );
        assert!(!lab.is_stale());
    });
    for (control, step) in [
        ("next", 1),
        ("next-miss-0", 3),
        ("eviction-diff", 4),
        ("next-hit-diff", 5),
        ("prev-miss-1", 4),
        ("step-2", 2),
        ("first", 0),
        ("last", 5),
        ("prev", 4),
    ] {
        click(&mut cx, control);
        assert_eq!(
            cx.read(|cx| lab.read(cx).result.as_ref().unwrap().step),
            step,
            "{control}"
        );
    }

    let jump = cx.read(|cx| lab.read(cx).jump.clone());
    input(&mut cx, &jump, "1");
    click(&mut cx, "jump");
    assert_eq!(cx.read(|cx| lab.read(cx).result.as_ref().unwrap().step), 1);

    click(&mut cx, "hit-rate-chart");
    assert_eq!(cx.read(|cx| lab.read(cx).result.as_ref().unwrap().step), 3);

    let manual = cx.read(|cx| lab.read(cx).manual.clone());
    input(&mut cx, &manual, "0 0xGG 8");
    click(&mut cx, "run");
    cx.read(|cx| {
        let lab = lab.read(cx);
        assert!(lab.is_stale());
        assert_eq!(lab.result.as_ref().unwrap().step, 3);
        assert!(
            lab.form_error
                .as_ref()
                .unwrap()
                .message
                .contains("第 2 个地址")
        );
        assert_eq!(manual.read(cx).value().as_ref(), "0 0xGG 8");
    });

    let block_size = cx.read(|cx| lab.read(cx).fields[1].clone());
    input(&mut cx, &block_size, "3");
    assert_eq!(
        cx.read(|cx| lab.read(cx).configuration(cx).unwrap_err()[1].clone()),
        Some("块大小必须是 2 的幂".into()),
    );
    input(&mut cx, &block_size, "4");
    click(&mut cx, EXAMPLES[1].name);
    click(&mut cx, "run");
    cx.read(|cx| {
        let lab = lab.read(cx);
        let result = lab.result.as_ref().unwrap();
        assert_eq!(result.step, 0);
        assert_eq!(result.experiment.left.final_totals().hits, 3);
        assert!(!lab.is_stale());
    });
}

#[gpui::test]
fn presets_generator_preview_export_and_large_jump(cx: &mut TestAppContext) {
    let (lab, mut cx) = open(cx);
    click(&mut cx, EXAMPLES[3].name);
    click(&mut cx, "run");
    cx.read(|cx| {
        let lab = lab.read(cx);
        let result = lab.result.as_ref().unwrap();
        assert!(lab.source == Source::Generator);
        assert_eq!(result.experiment.len(), 808);
        assert_eq!(result.experiment.left.final_totals().hits, 796);
        assert_eq!(
            result
                .experiment
                .right
                .as_ref()
                .unwrap()
                .final_totals()
                .hits,
            4
        );
    });

    click(&mut cx, EXAMPLES[2].name);
    click(&mut cx, "generate");
    let addresses = cx.read(|cx| {
        let lab = lab.read(cx);
        let generated = lab.generated.as_ref().unwrap();
        assert_eq!(generated.addresses.len(), 1600);
        assert_eq!(generated.summary.unwrap().1.blocks, 804);
        // The example already ran, and previewing the same parameters keeps it current.
        assert!(!lab.is_stale());
        generated.addresses.clone()
    });
    let path =
        std::env::temp_dir().join(format!("cache-lab-test-export-{}.txt", std::process::id()));
    click(&mut cx, "export");
    cx.simulate_new_path_selection(|_| Some(path.clone()));
    cx.run_until_parked();
    let file = fs::File::open(&path).unwrap();
    let exported = read_sequence(BufReader::new(file)).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(exported, &*addresses);
    cx.read(|cx| assert!(lab.read(cx).notice.as_ref().unwrap().starts_with("已导出")));

    cx.update(|window, cx| {
        lab.update(cx, |lab, cx| {
            lab.workload.update(cx, |menu, cx| {
                menu.set_selected_value(&"random-hot", window, cx);
                cx.emit(gpui_component::select::SelectEvent::Confirm(Some(
                    "random-hot",
                )));
            });
        })
    });
    cx.run_until_parked();
    let (count, jump) = cx.read(|cx| {
        let lab = lab.read(cx);
        let ParameterInput::Text(count) = &lab.parameters[0] else {
            panic!("count input missing");
        };
        (count.clone(), lab.jump.clone())
    });
    input(&mut cx, &count, "1000000");
    click(&mut cx, "run");
    input(&mut cx, &jump, "999423");
    click(&mut cx, "jump");
    cx.read(|cx| {
        let result = lab.read(cx).result.as_ref().unwrap();
        assert_eq!(result.experiment.len(), 1_000_000);
        assert_eq!(result.step, 999_423);
    });
    cx.simulate_resize(size(px(940.), px(650.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("hit-rate-chart").unwrap().size.width > px(0.));
}

#[cfg(feature = "test-policies")]
#[gpui::test]
fn registered_policy_can_run_from_the_desktop_form(cx: &mut TestAppContext) {
    let (lab, mut cx) = open(cx);
    let select = |id, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            lab.update(cx, |lab, cx| {
                lab.primary.update(cx, |menu, cx| {
                    menu.set_selected_value(&id, window, cx);
                    cx.emit(gpui_component::select::SelectEvent::Confirm(Some(id)));
                });
                assert_eq!(selected(&lab.primary, cx), id);
            })
        });
        cx.run_until_parked();
    };
    click(&mut cx, EXAMPLES[0].name);
    select("always-zero", &mut cx);
    click(&mut cx, "run");
    cx.read(|cx| {
        let result = lab.read(cx).result.as_ref().unwrap();
        assert_eq!(result.experiment.left.policy().id, "always-zero");
        assert!(result.experiment.right.is_some());
    });
    select("invalid-victim", &mut cx);
    click(&mut cx, "run");
    cx.read(|cx| {
        let lab = lab.read(cx);
        assert!(lab.is_stale());
        assert!(
            lab.run_error
                .as_ref()
                .unwrap()
                .contains("invalid-victim 在第 4 步")
        );
    });
}

#[gpui::test]
fn file_source_keeps_previous_import_on_error(cx: &mut TestAppContext) {
    let (lab, mut cx) = open(cx);
    click(&mut cx, "导入文件");
    let directory = tempfile::tempdir().unwrap();
    let ok = directory.path().join("ok.txt");
    let invalid = directory.path().join("invalid.txt");
    fs::write(&ok, "# four reads\n0\n0x40\n0x80\n0\n").unwrap();
    fs::write(&invalid, "# bad address\n\n0xGG\n").unwrap();
    let deliver = |path, cx: &mut VisualTestContext| {
        let result = crate::model::load_file(path).map(Some);
        cx.update(|_, cx| lab.update(cx, |lab, cx| lab.finish_import(result, cx)));
        cx.run_until_parked();
    };
    deliver(ok, &mut cx);
    click(&mut cx, "run");
    deliver(invalid, &mut cx);
    cx.read(|cx| {
        let lab = lab.read(cx);
        assert_eq!(lab.imported.as_ref().unwrap().description, "ok.txt");
        assert!(lab.form_error.as_ref().unwrap().message.contains("第 3 行"));
        assert!(!lab.is_stale());
        assert_eq!(lab.result.as_ref().unwrap().experiment.len(), 4);
    });
}

#[gpui::test]
fn aging_policy_runs_with_the_selected_parameters(cx: &mut TestAppContext) {
    let (lab, mut cx) = open(cx);
    cx.update(|window, cx| {
        lab.update(cx, |lab, cx| {
            lab.secondary.update(cx, |menu, cx| {
                menu.set_selected_value(&"aging-protected-lru", window, cx);
                cx.emit(gpui_component::select::SelectEvent::Confirm(Some(
                    "aging-protected-lru",
                )));
            });
            lab.decay_clock.update(cx, |menu, cx| {
                menu.set_selected_value(&"global", window, cx);
                cx.emit(gpui_component::select::SelectEvent::Confirm(Some("global")));
            });
        })
    });
    cx.run_until_parked();
    let strength = cx.read(|cx| lab.read(cx).aging_fields[0].clone());
    input(&mut cx, &strength, "12");
    click(&mut cx, "run");
    cx.read(|cx| {
        let result = lab.read(cx).result.as_ref().unwrap();
        let track = result.experiment.right.as_ref().unwrap();
        assert_eq!(track.policy().id, "aging-protected-lru");
        assert_eq!(track.aging_options().strength(), 12.);
        assert_eq!(
            track.aging_options().clock(),
            cache_core::DecayClock::GlobalAccesses
        );
    });
    input(&mut cx, &strength, "-1");
    click(&mut cx, "run");
    cx.read(|cx| {
        let lab = lab.read(cx);
        assert!(lab.is_stale());
        assert_eq!(lab.run_error.as_deref(), Some("保护量 B 必须为有限非负数"));
    });
}

#[gpui::test]
fn aging_example_recovers_where_protection_sticks(cx: &mut TestAppContext) {
    let (lab, mut cx) = open(cx);
    let example = EXAMPLES
        .iter()
        .find(|example| {
            example.workload == Some("phases")
                && example.policies == ("protected-lru", "aging-protected-lru")
        })
        .unwrap();
    click(&mut cx, example.name);
    click(&mut cx, "run");
    cx.read(|cx| {
        let lab = lab.read(cx);
        let result = lab.result.as_ref().unwrap();
        assert_eq!(result.experiment.left.final_totals().hits, 4);
        let right = result.experiment.right.as_ref().unwrap();
        assert_eq!(right.final_totals().hits, 776);
        assert_eq!(lab.chart_window.read(cx).value(), "8");
    });
}

#[gpui::test]
fn examples_run_immediately_and_keys_navigate(cx: &mut TestAppContext) {
    let (lab, mut cx) = open(cx);
    click(&mut cx, EXAMPLES[0].name);
    let step = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let lab = lab.read(cx);
            assert!(!lab.is_stale());
            lab.result.as_ref().unwrap().step
        })
    };
    assert_eq!(step(&mut cx), 0);
    for (keys, expected) in [("right right", 2), ("left", 1), ("end", 5), ("home", 0)] {
        cx.simulate_keystrokes(keys);
        assert_eq!(step(&mut cx), expected, "{keys}");
    }

    // Enter in a configuration field reruns with the edited value.
    let capacity = cx.read(|cx| lab.read(cx).fields[0].clone());
    input(&mut cx, &capacity, "16");
    assert!(cx.read(|cx| lab.read(cx).is_stale()));
    cx.update(|_, cx| {
        capacity.update(cx, |_, cx| {
            cx.emit(gpui_component::input::InputEvent::PressEnter { secondary: false })
        })
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let lab = lab.read(cx);
        assert!(!lab.is_stale());
        assert_eq!(
            lab.result
                .as_ref()
                .unwrap()
                .experiment
                .geometry
                .config()
                .capacity,
            16
        );
    });
}
