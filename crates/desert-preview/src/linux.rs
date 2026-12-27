use desert_overlay::{
    dynmodel,
    menu::{accent, Menu},
};
use desert_ui::{Atlas, Frame, Input, Ui};
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use std::{error::Error, fs::File, io::BufWriter, time::Instant};

const WIDTH: usize = 1120;
const HEIGHT: usize = 780;

fn input(window: &Window, held: bool) -> Input {
    let down = window.get_mouse_down(MouseButton::Left);
    let mut input = Input {
        pointer: window.get_mouse_pos(MouseMode::Pass).map(|(x, y)| [x, y]).unwrap_or([-1.; 2]),
        down,
        pressed: down && !held,
        wheel: window.get_scroll_wheel().map_or(0., |(_, v)| v),
        ..Input::default()
    };
    for key in window.get_keys_pressed(KeyRepeat::Yes) {
        match key {
            Key::Escape => input.escape = true,
            Key::Tab => input.page = if window.is_key_down(Key::LeftShift) { -1 } else { 1 },
            Key::Enter => input.enter = true,
            Key::Backspace => input.backspace = true,
            Key::Period => input.text.push('.'),
            Key::Minus => input.text.push('-'),
            Key::Space => input.text.push(' '),
            Key::Apostrophe => input.text.push('\''),
            _ if key <= Key::Key9 => input.text.push((b'0' + key as u8) as char),
            _ if (Key::A..=Key::Z).contains(&key) => {
                input.text.push((b'a' + key as u8 - Key::A as u8) as char)
            }
            _ => {}
        }
    }
    input
}

// The atlas is white with coverage in alpha. Sample at pixel centres,
// matching the linear DX12 sampler even for fractional glyph advances.
fn raster(frame: &Frame, atlas: &Atlas, buffer: &mut [u32], width: usize) {
    buffer.fill(0x0c1113);
    let [aw, ah] = atlas.size();
    let texel = |x: usize, y: usize| {
        atlas.pixels().get((y * aw as usize + x) * 4 + 3).copied().unwrap_or(0) as f32
    };
    for [a, _, b, _] in frame.vertices().as_chunks::<4>().0 {
        let [r, g, blue, alpha] = a.col.map(u32::from);
        let sx = (b.uv[0] - a.uv[0]) * aw as f32 / (b.pos[0] - a.pos[0]);
        let sy = (b.uv[1] - a.uv[1]) * ah as f32 / (b.pos[1] - a.pos[1]);
        let x0 = a.pos[0] as usize;
        let x1 = b.pos[0] as usize;
        for y in a.pos[1] as usize..b.pos[1] as usize {
            let Some(row) = buffer.get_mut(y * width + x0..y * width + x1) else { continue };
            let ty = a.uv[1] * ah as f32 - 0.5 + (y as f32 + 0.5 - a.pos[1]) * sy;
            let v = ty as usize;
            let fy = ty.fract();
            for (i, pixel) in row.iter_mut().enumerate() {
                let opacity = if sx == 0. {
                    alpha
                } else {
                    let tx = a.uv[0] * aw as f32 - 0.5 + (i as f32 + 0.5) * sx;
                    let u = tx as usize;
                    let fx = tx.fract();
                    let line = |k| texel(u, k) * (1. - fx) + texel(u + 1, k) * fx;
                    ((line(v) * (1. - fy) + line(v + 1) * fy) * alpha as f32 / 255.) as u32
                };
                let mix = |src: u32, shift: u32| {
                    ((src * opacity + ((*pixel >> shift) & 255) * (255 - opacity) + 127) / 255)
                        << shift
                };
                *pixel = mix(r, 16) | mix(g, 8) | mix(blue, 0);
            }
        }
    }
}

fn preview_entries() -> Vec<dynmodel::SectionEntry> {
    let mut sections = [
        desert_harvest::config::schema(),
        desert_overlay::config::schema(),
        desert_dispatch::config::schema(),
    ];
    sections.sort_by_key(|s| s.order);
    let now = Instant::now();
    sections
        .into_iter()
        .map(|section| dynmodel::SectionEntry {
            loaded: true,
            store: desert_overlay::store::Store::in_memory(dynmodel::DynModel::new(section), now),
        })
        .collect()
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let atlas = Atlas::new()?;
    let mut menu = Menu::default();
    let mut frame = Frame::default();
    let mut entries = preview_entries();
    let mut buffer = vec![0; WIDTH * HEIGHT];
    let mut draw = |input: Input, buf: &mut Vec<u32>, width: usize, height: usize| {
        let mut ui = Ui::begin(
            &atlas,
            &mut frame,
            [width as f32, height as f32],
            1.0,
            input,
            accent(&entries),
        );
        let close = menu.draw(&mut ui, &mut entries, true);
        buf.resize(width * height, 0);
        raster(&frame, &atlas, buf, width);
        close
    };
    if let Some(path) = std::env::args().nth(1) {
        let page = std::env::args().nth(2).map_or(Ok(0), |p| p.parse::<i32>())?;
        draw(Input { page, ..Input::default() }, &mut buffer, WIDTH, HEIGHT);
        let mut encoder =
            png::Encoder::new(BufWriter::new(File::create(path)?), WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut out = encoder.write_header()?;
        let bytes: Vec<u8> =
            buffer.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        out.write_image_data(&bytes)?;
        out.finish()?;
        return Ok(());
    }
    let mut window = Window::new(
        "Desert UI  /  Preview",
        WIDTH,
        HEIGHT,
        WindowOptions { resize: true, ..Default::default() },
    )?;
    window.set_target_fps(60);
    let mut held = false;
    while window.is_open() {
        let event = input(&window, held);
        held = event.down;
        let (width, height) = window.get_size();
        if width == 0 || height == 0 {
            window.update();
            continue;
        }
        if draw(event, &mut buffer, width, height) {
            break;
        }
        window.update_with_buffer(&buffer, width, height)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;
    struct Demo {
        entries: Vec<dynmodel::SectionEntry>,
        menu: Menu,
        frame: Frame,
    }
    impl Demo {
        fn new() -> Self {
            Self { entries: preview_entries(), menu: Menu::default(), frame: Frame::default() }
        }
        fn event(&mut self, input: Input) -> bool {
            self.at_size(input, [984., 684.], 1.)
        }
        fn at_size(&mut self, input: Input, size: [f32; 2], scale: f32) -> bool {
            static ATLAS: OnceLock<Atlas> = OnceLock::new();
            let atlas = ATLAS.get_or_init(|| Atlas::new().unwrap());
            let mut ui =
                Ui::begin(atlas, &mut self.frame, size, scale, input, accent(&self.entries));
            self.menu.draw(&mut ui, &mut self.entries, true)
        }
        fn panel_origin(&self) -> [f32; 2] {
            // The shadow can be clipped at the edge. Use the actual panel fill.
            self.frame.vertices().iter().find(|v| v.col == [24, 29, 30, 251]).unwrap().pos
        }
        fn click(&mut self, x: f32, y: f32) {
            assert!(!self.event(Input {
                pointer: [x + 12., y + 12.],
                pressed: true,
                down: true,
                ..Input::default()
            }));
        }
        fn value(&self, name: &str, key: &str) -> &str {
            self.entries
                .iter()
                .find(|e| e.ini_section() == name)
                .unwrap()
                .store
                .model
                .get(key)
                .unwrap()
        }
    }

    fn mouse(pointer: [f32; 2], pressed: bool, down: bool) -> Input {
        Input { pointer, pressed, down, ..Input::default() }
    }

    #[test]
    fn header_preserves_grab_offset_and_moves_all_hit_targets_at_125_percent() {
        let mut d = Demo::new();
        let size = [1920., 1080.];
        d.at_size(mouse([860., 178.], true, true), size, 1.25);
        assert_eq!(d.panel_origin(), [360., 128.]);
        d.at_size(mouse([1030., 250.], false, true), size, 1.25);
        assert_eq!(d.panel_origin(), [530., 200.]);
        d.at_size(mouse([1030., 250.], false, false), size, 1.25);
        d.menu.cancel(); // Hide and reopen in the same game session.
        d.at_size(Input::default(), size, 1.25);
        assert_eq!(d.panel_origin(), [530., 200.]);
        assert!(d.entries.iter().all(|e| !e.store.dirty()));
        assert_eq!(d.value("Harvest", "AutoGather"), "0");
        d.at_size(mouse([1642., 478.], true, true), size, 1.25);
        assert_eq!(d.value("Harvest", "AutoGather"), "1");
        assert!(d.at_size(mouse([1672., 261.], true, true), size, 1.25));
    }

    #[test]
    fn bounds_survive_resize_and_focus_loss_ends_drag() {
        let mut d = Demo::new();
        let size = [1920., 1080.];
        d.at_size(mouse([860., 178.], true, true), size, 1.25);
        d.at_size(mouse([-20., -30.], false, true), size, 1.25);
        assert_eq!(d.panel_origin(), [0., 0.]);
        d.at_size(mouse([2100., 1200.], false, true), size, 1.25);
        assert_eq!(d.panel_origin(), [720., 255.]);
        d.menu.cancel();
        d.at_size(mouse([100., 90.], false, true), [1360., 800.], 1.);
        assert_eq!(d.panel_origin(), [400., 140.]);
        d.at_size(Input::default(), [800., 600.], 1.25);
        assert!(d
            .frame
            .vertices()
            .iter()
            .all(|v| (0.0..=800.).contains(&v.pos[0]) && (0.0..=600.).contains(&v.pos[1])));
        assert!(d.entries.iter().all(|e| !e.store.dirty()));
    }

    #[test]
    fn modal_and_slider_do_not_let_header_steal_the_drag() {
        let mut d = Demo::new();
        d.click(852., 529.); // Open numeric editor.
        d.click(520., 53.); // Dismiss it by clicking the header.
        d.event(mouse([800., 300.], false, true));
        assert_eq!(d.panel_origin(), [12., 12.]);
        d.event(Input::default());
        d.click(660., 529.);
        d.event(mouse([710., 50.], false, true));
        assert!(d.menu.dragging());
        assert_eq!(d.panel_origin(), [12., 12.]);
    }

    #[test]
    fn preset_toggle_and_save_isolation() {
        let mut d = Demo::new();
        d.click(480., 163.);
        assert_eq!(d.value("Harvest", "GatherLogging"), "0");
        assert_eq!(d.value("Harvest", "GatherForaging"), "1");
        d.click(720., 309.);
        assert_eq!(d.value("Harvest", "GatherLogging"), "1");
        let entry = d.entries.iter_mut().find(|e| e.ini_section() == "Harvest").unwrap();
        assert!(entry.store.dirty());
        assert!(entry.store.flush(Instant::now(), true).is_none());
        assert!(entry.store.path().as_os_str().is_empty());
        assert!(entry.store.status.is_none());
    }

    #[test]
    fn single_press_draws_the_new_state_and_a_hold_does_not_repeat() {
        let mut demo = Demo::new();
        let pointer = [902., 234.]; // Auto gather switch, including the frame margin.
        let track =
            |frame: &Frame| frame.vertices().iter().find(|v| v.pos == [892., 224.]).map(|v| v.col);
        demo.event(Input { pointer, ..Input::default() });
        let before = track(&demo.frame);
        assert_eq!(demo.value("Harvest", "AutoGather"), "0");
        demo.event(Input { pointer, pressed: true, down: true, ..Input::default() });
        assert_eq!(demo.value("Harvest", "AutoGather"), "1");
        assert_eq!(track(&demo.frame), Some(accent(&demo.entries)));
        assert_ne!(before, track(&demo.frame));
        for down in [true, true, false] {
            demo.event(Input { pointer, down, ..Input::default() });
            assert_eq!(demo.value("Harvest", "AutoGather"), "1");
        }
        // Quick click released before the next frame.
        demo.event(Input { pointer, pressed: true, ..Input::default() });
        assert_eq!(demo.value("Harvest", "AutoGather"), "0");
        assert_eq!(track(&demo.frame), before);
    }

    #[test]
    fn modal_blocks_underlying_controls_and_validates_number() {
        let mut d = Demo::new();
        d.click(86., 237.);
        d.click(852., 205.);
        assert!(!d.event(Input { text: "999999".into(), enter: true, ..Input::default() }));
        assert_eq!(d.value("Dispatch", "Speed"), "1");
        assert!(!d.event(Input { escape: true, ..Input::default() }));
        d.click(852., 205.);
        d.event(Input { text: "3".into(), enter: true, ..Input::default() });
        assert_eq!(d.value("Dispatch", "Speed"), "3");
        d.click(852., 205.);
        d.click(350., 123.);
        assert_eq!(d.value("Dispatch", "Enabled"), "1");
        assert!(d.event(Input { escape: true, ..Input::default() }));
    }

    #[test]
    fn slider_captures_drag_and_releases_outside() {
        let mut d = Demo::new();
        d.click(660., 529.);
        assert!(d.menu.dragging());
        d.event(Input { pointer: [1100., 100.], down: true, ..Input::default() });
        assert_eq!(d.value("Harvest", "GroundItems"), "100");
        d.event(Input::default());
        assert!(!d.menu.dragging());
    }

    #[test]
    fn nearby_trust_slider_and_radius_release_on_navigation() {
        let mut d = Demo::new();
        d.event(Input { page: 2, ..Input::default() });
        d.click(320., 246.);
        assert!(d.menu.dragging());
        d.event(Input::default());
        assert!(!d.menu.dragging());
        d.click(850., 246.);
        d.event(Input::default());
        d.click(555., 120.);
        assert!(d.menu.dragging());
        d.event(Input { page: 1, ..Input::default() });
        assert!(!d.menu.dragging());
        assert_eq!(d.value("Harvest", "KeyToggle"), "F10");
    }

    #[test]
    fn limit_editor_consumes_escape_without_closing_menu_or_editing_ini() {
        let mut d = Demo::new();
        d.event(Input { page: 3, ..Input::default() });
        d.click(365., 175.);
        d.event(Input { text: "camel cricket".into(), ..Input::default() });
        d.click(870., 260.);
        let escape = Input { escape: true, ..Input::default() };
        assert!(!d.event(escape.clone()));
        d.click(870., 260.);
        d.event(Input { text: "49".into(), enter: true, ..Input::default() });
        assert!(d.event(escape));
        assert!(d.entries.iter().all(|e| !e.store.dirty()));
    }

    #[test]
    fn key_picker_and_scroll() {
        let mut d = Demo::new();
        d.event(Input { page: 4, ..Input::default() });
        assert_eq!(d.value("Harvest", "KeyToggle"), "F10");
        d.click(823., 165.);
        d.event(Input { wheel: 10., ..Input::default() });
        d.click(370., 214.);
        assert_eq!(d.value("Harvest", "KeyToggle"), "F1");
        d.event(Input { page: 1, ..Input::default() });
        let before = d.value("Harvest", "SurveyLines").parse::<u32>().unwrap();
        d.click(780., 208.);
        assert_eq!(d.value("Harvest", "SurveyLines"), (before + 16).to_string());
    }

    #[test]
    fn every_page_and_scroll_extreme_fits_the_viewport() {
        let mut d = Demo::new();
        for _ in 0..6 {
            for wheel in [0., -100., 100.] {
                d.event(Input { wheel, ..Input::default() });
                assert!(!d.frame.indices().is_empty());
                assert!(d.frame.vertices().len() < 65536);
                for v in d.frame.vertices() {
                    assert!((0.0..=984.).contains(&v.pos[0]) && (0.0..=684.).contains(&v.pos[1]));
                    assert!(v.uv.iter().all(|uv| (0.0..=1.0).contains(uv)));
                }
            }
            d.event(Input { page: 1, ..Input::default() });
        }
    }
}
