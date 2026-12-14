use std::fs;
use std::time::{Duration, SystemTime};

use agsnap::{
    APP_VERSION, BalloonShot, CLEANUP_INTERVAL_MS, CivilTime, ClickSeries,
    DEFAULT_CAPTION_SIZE, DEFAULT_EDITOR_HEIGHT, DEFAULT_EDITOR_WIDTH,
    DEFAULT_GALLERY_ZOOM, DEFAULT_LENS_HEIGHT, DEFAULT_LENS_WIDTH,
    DEFAULT_MAIN_HEIGHT, DEFAULT_MAIN_WIDTH, DEFAULT_PEEK_DELAY,
    DEFAULT_PEEK_ONE_SCALE, DEFAULT_PEEK_TWO_SCALE, DEFAULT_RETENTION_DAYS,
    DEFAULT_TAPE_HEIGHT, DEFAULT_TAPE_WIDTH, HC_ACTION, INSTANCE_MUTEX_NAME,
    Modifiers, MouseDecision, NOTES_FILE, OWNED_FORMAT_NAMES, Rect,
    SETTINGS_FILE, Settings, ShotEditError, TextId, UiLanguage, VK_ESCAPE,
    VK_MENU, WM_KEY_DOWN, WM_KEY_UP, WM_LEFT_BUTTON_DOWN, WM_LEFT_BUTTON_UP,
    WM_MOUSE_MOVE, WM_RIGHT_BUTTON_DOWN, WM_RIGHT_BUTTON_UP, WM_SYS_KEY_DOWN,
    WM_SYS_KEY_UP, WindowHit, WindowRole, adopt_legacy_shots,
    apply_window_placement, attach_shot_notes, caption_clock, catalog_tags,
    choose_bounds, cleanup_interval_ms, clipboard_path, copy_shot_note,
    create_shot_path, decide_mouse, default_shot_tags, delete_library_shots,
    delete_older_than, delete_unlocked_older_than, dib_from_top_down,
    editor_window_label, filter_tag_suggestions, first_heading, format_gesture,
    format_ocr_notice, has_window_position, hdrop_blob, instance_mutex_name,
    is_day_folder, is_drag_threshold, is_editor_label, is_gallery_day_break,
    is_gallery_window_title, is_inside, is_lens_label, is_message_window_class,
    is_ocr_language_tag, is_png, is_shot_locked, join_markdown_blocks,
    lens_window_label, list_gallery, load_notes_from, load_settings_from,
    markdown_from_ocr, markdown_sidecar_path, next_edited_shot_path,
    normalize_caption_size, normalize_day_text, normalize_editor_height,
    normalize_editor_width, normalize_gallery_zoom, normalize_lens_height,
    normalize_lens_width, normalize_main_height, normalize_main_width,
    normalize_memo, normalize_ornament, normalize_peek_delay,
    normalize_peek_scale, normalize_peek_two_scale, normalize_pin_offset,
    normalize_pin_size, normalize_tags, normalize_tape_height,
    normalize_tape_width, normalize_theme, normalize_tilt, ocr_pack_status,
    original_shot_name, peek_scale_options_after, preferred_ocr_tag,
    read_history_text, read_modifiers, read_panel_open, read_polaroid,
    read_retention, read_shot_file, read_tape_visible, read_tilt,
    rect_from_points, rejects_file_group_descriptor, remove_shot_notes,
    save_prompt_choice, save_settings_to, set_shots_locked, shot_matches_query,
    should_swallow_alt, should_swallow_escape, tag_query_prefix, taken_text,
    text, upsert_shot_note, upsert_shot_notes, window_role_from_label,
    write_edited_shot, write_modifiers, write_panel_open, write_polaroid,
    write_retention, write_tape_visible, write_tilt,
};

const RECTANGLE: i32 = 8;

#[test]
fn element_bounds_follow_the_csharp_rules() {
    let window = Rect::from_xywh(0, 0, 200, 100);
    assert_eq!(choose_bounds(window, None), window);
    let element = Rect::from_xywh(10, 10, 40, 20);
    assert_eq!(choose_bounds(window, Some(element)), element);
    let covered = Rect::from_xywh(0, 0, 100, 100);
    let almost = Rect::from_xywh(0, 0, 95, 95);
    assert_eq!(choose_bounds(covered, Some(almost)), covered);
    let tiny = Rect::from_xywh(1, 1, 8, 8);
    let outside = Rect::from_xywh(-10, 0, 20, 20);
    assert_eq!(choose_bounds(window, Some(tiny)), window);
    assert_eq!(choose_bounds(window, Some(outside)), window);
}

#[test]
fn click_series_waits_then_collapses_a_double() {
    let mut series = ClickSeries::default();
    let first = series.observe_down(10, 20, false, RECTANGLE, RECTANGLE);
    assert!(first.ready.is_none() && first.is_waiting);
    let second = series.observe_down(12, 21, false, RECTANGLE, RECTANGLE);
    assert!(!second.is_waiting);
    assert_eq!(
        second.ready,
        Some(agsnap::ClickChoice {
            x: 10,
            y: 20,
            whole_window: false,
            is_double: true,
        })
    );
}

#[test]
fn quiet_expire_is_a_single_click() {
    let mut series = ClickSeries::default();
    series.observe_down(10, 20, true, RECTANGLE, RECTANGLE);
    let expired = series.expire();
    assert_eq!(
        expired.ready,
        Some(agsnap::ClickChoice {
            x: 10,
            y: 20,
            whole_window: true,
            is_double: false,
        })
    );
    assert!(series.expire().ready.is_none());
}

#[test]
fn second_down_outside_fires_the_first() {
    let mut series = ClickSeries::default();
    series.observe_down(10, 20, false, RECTANGLE, RECTANGLE);
    let observed = series.observe_down(30, 20, false, RECTANGLE, RECTANGLE);
    assert!(observed.is_waiting);
    assert_eq!(observed.ready.unwrap().x, 10);
    assert!(!observed.ready.unwrap().is_double);
    assert_eq!(series.expire().ready.unwrap().x, 30);
}

#[test]
fn other_button_is_not_a_double() {
    let mut series = ClickSeries::default();
    series.observe_down(4, 5, false, RECTANGLE, RECTANGLE);
    let observed = series.observe_down(4, 5, true, RECTANGLE, RECTANGLE);
    assert!(observed.is_waiting);
    assert!(!observed.ready.unwrap().whole_window);
}

#[test]
fn edge_of_the_rectangle_is_outside() {
    assert!(is_inside(0, 0, 3, 3, 8, 8));
    assert!(!is_inside(0, 0, 4, 0, 8, 8));
    assert!(!is_inside(0, 0, 0, 4, 8, 8));
}

#[test]
fn modifiers_round_trip_and_alt_guard() {
    assert_eq!(Modifiers::DEFAULT.format(), "Ctrl+Shift+Alt");
    assert!(Modifiers::DEFAULT.matches(true, true, true));
    assert!(!Modifiers::DEFAULT.matches(true, true, false));
    let empty = Modifiers::parse(" ");
    assert!(!empty.has_any());
    assert!(!empty.matches(false, false, false));
    let directory = std::env::temp_dir().join(format!(
        "agsnap-mod-{}",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = directory.join("modifiers.txt");
    let modifiers = Modifiers {
        control: true,
        shift: false,
        alt: true,
    };
    write_modifiers(&path, modifiers).unwrap();
    let actual = read_modifiers(&path);
    assert_eq!(actual, modifiers);
    assert!(actual.should_suppress_alt(true, false));
    assert!(!actual.should_suppress_alt(false, false));
    let missing = directory.join("missing.txt");
    assert_eq!(read_modifiers(&missing), Modifiers::DEFAULT);
    let _ = fs::remove_dir_all(directory);
    for message in [WM_KEY_DOWN, WM_KEY_UP, WM_SYS_KEY_DOWN, WM_SYS_KEY_UP] {
        assert!(should_swallow_alt(
            message,
            VK_MENU,
            Modifiers::DEFAULT,
            true,
            true
        ));
    }
    assert!(!should_swallow_alt(
        WM_SYS_KEY_DOWN,
        VK_MENU,
        Modifiers::DEFAULT,
        false,
        false
    ));
    assert!(!should_swallow_alt(
        WM_KEY_DOWN,
        0x41,
        Modifiers::DEFAULT,
        true,
        true
    ));
    let alt_only = Modifiers {
        control: false,
        shift: false,
        alt: true,
    };
    assert!(!should_swallow_alt(
        WM_KEY_DOWN,
        VK_MENU,
        alt_only,
        true,
        true
    ));
}

#[test]
fn mouse_hook_decisions_match_the_gate() {
    let down = decide_mouse(
        HC_ACTION,
        WM_LEFT_BUTTON_DOWN,
        true,
        false,
        false,
        false,
        Some((40000, -20)),
    );
    assert_eq!(
        down,
        MouseDecision::Post {
            message: agsnap::WM_APP_BEGIN_DRAG,
            x: 40000,
            y: -20,
        }
    );
    assert_eq!(
        decide_mouse(
            HC_ACTION,
            WM_MOUSE_MOVE,
            true,
            false,
            false,
            false,
            Some((1, 2))
        ),
        MouseDecision::Pass
    );
    assert_eq!(
        decide_mouse(
            HC_ACTION,
            WM_LEFT_BUTTON_DOWN,
            false,
            false,
            false,
            false,
            Some((1, 2))
        ),
        MouseDecision::Pass
    );
    assert_eq!(
        decide_mouse(
            HC_ACTION,
            WM_LEFT_BUTTON_DOWN,
            true,
            true,
            false,
            false,
            Some((1, 2))
        ),
        MouseDecision::Pass
    );
    assert_eq!(
        decide_mouse(
            HC_ACTION,
            WM_RIGHT_BUTTON_DOWN,
            true,
            false,
            false,
            false,
            Some((40000, -20))
        ),
        MouseDecision::Post {
            message: agsnap::WM_APP_CAPTURE_WINDOW,
            x: 40000,
            y: -20,
        }
    );
    assert_eq!(
        decide_mouse(
            HC_ACTION,
            WM_RIGHT_BUTTON_UP,
            true,
            false,
            false,
            false,
            Some((1, 2))
        ),
        MouseDecision::Swallow
    );
    assert_eq!(
        decide_mouse(
            HC_ACTION,
            WM_RIGHT_BUTTON_UP,
            true,
            true,
            false,
            false,
            Some((1, 2))
        ),
        MouseDecision::Swallow
    );
}

#[test]
fn mouse_hook_posts_region_drag_motion() {
    let moved = decide_mouse(
        HC_ACTION,
        WM_MOUSE_MOVE,
        false,
        false,
        true,
        false,
        Some((40, -8)),
    );
    assert_eq!(
        moved,
        MouseDecision::Forward {
            message: agsnap::WM_APP_REGION_MOVE,
            x: 40,
            y: -8,
        }
    );
    let up = decide_mouse(
        HC_ACTION,
        WM_LEFT_BUTTON_UP,
        false,
        false,
        false,
        true,
        Some((41, 9)),
    );
    assert_eq!(
        up,
        MouseDecision::Post {
            message: agsnap::WM_APP_REGION_UP,
            x: 41,
            y: 9,
        }
    );
    let cancel = decide_mouse(
        HC_ACTION,
        WM_RIGHT_BUTTON_DOWN,
        true,
        false,
        true,
        true,
        Some((1, 2)),
    );
    assert_eq!(
        cancel,
        MouseDecision::Post {
            message: agsnap::WM_APP_REGION_CANCEL,
            x: 0,
            y: 0,
        }
    );
}

#[test]
fn click_series_discard_drops_a_pending_click() {
    let mut series = ClickSeries::default();
    series.observe_down(10, 20, false, RECTANGLE, RECTANGLE);
    assert_eq!(series.pending_origin(), Some((10, 20)));
    series.discard();
    assert!(series.pending_origin().is_none());
    assert!(series.expire().ready.is_none());
}

#[test]
fn inverted_drag_becomes_a_positive_rect() {
    let actual = rect_from_points(80, 40, 10, 90);
    assert_eq!(actual, Rect::from_xywh(10, 40, 70, 50));
    let screen = Rect::from_xywh(-1920, 0, 3840, 1080);
    assert_eq!(
        screen.client_hole(Rect::from_xywh(10, 20, 30, 40)),
        Rect::from_xywh(1930, 20, 30, 40)
    );
    assert!(
        screen
            .client_hole(Rect::from_xywh(-4000, -4000, 10, 10))
            .is_empty()
    );
    assert!(!is_drag_threshold(10, 10, 13, 10, 4, 4));
    assert!(is_drag_threshold(10, 10, 14, 10, 4, 4));
}

#[test]
fn escape_is_swallowed_only_while_picking_a_region() {
    assert!(should_swallow_escape(WM_KEY_DOWN, VK_ESCAPE, true));
    assert!(!should_swallow_escape(WM_KEY_DOWN, VK_ESCAPE, false));
    assert!(!should_swallow_escape(WM_KEY_DOWN, VK_MENU, true));
}

#[test]
fn hdrop_and_dib_layouts() {
    let path = r"C:\shots\Screenshot-20261011-220509.png";
    let actual = hdrop_blob(path);
    assert_eq!(i32::from_le_bytes(actual[0..4].try_into().unwrap()), 20);
    assert_eq!(i32::from_le_bytes(actual[16..20].try_into().unwrap()), 1);
    let text = String::from_utf16_lossy(&bytemuck_u16(&actual[20..]));
    assert!(text.starts_with(&format!("{path}\0\0")));
    let many = agsnap::hdrop_paths(&[r"C:\a.png", r"C:\b.png"]);
    assert_eq!(i32::from_le_bytes(many[16..20].try_into().unwrap()), 1);
    let many_text = String::from_utf16_lossy(&bytemuck_u16(&many[20..]));
    assert!(many_text.starts_with("C:\\a.png\0C:\\b.png\0\0"));
    assert_eq!(
        clipboard_path(std::path::Path::new(r"\\?\C:\shots\a.png")),
        r"C:\shots\a.png"
    );
    assert_eq!(
        clipboard_path(std::path::Path::new(r"\\?\UNC\server\share\a.png")),
        r"\\server\share\a.png"
    );
    let pixels = [
        0u8, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255,
    ];
    let dib = dib_from_top_down(&pixels, 2, 2).unwrap();
    assert_eq!(i32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
    assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 2);
    assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2);
    assert_eq!(i16::from_le_bytes(dib[14..16].try_into().unwrap()), 32);
    assert_eq!(dib[40], 255);
    assert_eq!(dib[41], 0);
    assert_eq!(dib[42], 0);
    assert_eq!(dib[48], 0);
    assert_eq!(dib[49], 0);
    assert_eq!(dib[50], 255);
    assert!(rejects_file_group_descriptor("FileGroupDescriptorW"));
    assert_eq!(OWNED_FORMAT_NAMES[1], "PNG");
}

fn bytemuck_u16(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

#[test]
fn shot_names_stay_gregorian() {
    let when = CivilTime {
        year: 2026,
        month: 10,
        day: 11,
        hour: 22,
        minute: 5,
        second: 9,
    };
    let directory = temp_dir("shot");
    let actual = create_shot_path(when, &directory).unwrap();
    assert_eq!(
        actual,
        directory
            .join("2026-10-11")
            .join("Screenshot-20261011-220509.png")
    );
    fs::write(&actual, [1]).unwrap();
    let second = create_shot_path(when, &directory).unwrap();
    assert_eq!(
        second,
        directory
            .join("2026-10-11")
            .join("Screenshot-20261011-220509-2.png")
    );
    assert!(is_day_folder("2026-10-11"));
    assert!(!is_day_folder("2026-02-31"));
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn edited_shots_use_a_modify_prefix() {
    assert_eq!(
        original_shot_name("Screenshot-20261021-140000.png"),
        "Screenshot-20261021-140000.png"
    );
    assert_eq!(
        original_shot_name("Modify_Screenshot-20261021-140000.png"),
        "Screenshot-20261021-140000.png"
    );
    assert_eq!(
        original_shot_name("Modify2_Screenshot-20261021-140000.png"),
        "Screenshot-20261021-140000.png"
    );
    assert_eq!(
        taken_text("Modify_Screenshot-20261021-140000.png"),
        "2026-10-21 14:00:00"
    );
    assert!(is_png(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1]));
    assert!(!is_png(&[1, 2, 3]));
    let directory = temp_dir("edit");
    let source = directory.join("Screenshot-20261021-140000.png");
    let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1];
    fs::write(&source, png).unwrap();
    let first = next_edited_shot_path(&source).unwrap();
    assert_eq!(
        first.file_name().unwrap(),
        "Modify_Screenshot-20261021-140000.png"
    );
    let saved = write_edited_shot(&source, &png, &directory).unwrap();
    assert_eq!(saved, first);
    let again = write_edited_shot(&source, &png, &directory).unwrap();
    assert_eq!(
        again.file_name().unwrap(),
        "Modify2_Screenshot-20261021-140000.png"
    );
    assert_eq!(read_shot_file(&source, &directory).unwrap(), png.to_vec());
    let gallery = list_gallery(&directory);
    assert_eq!(gallery.shots.len(), 3);
    let outside = temp_dir("edit-out");
    let alien = outside.join("Screenshot-20261021-140000.png");
    fs::write(&alien, png).unwrap();
    assert_eq!(
        write_edited_shot(&alien, &png, &directory),
        Err(ShotEditError::OutsideLibrary)
    );
    assert_eq!(
        write_edited_shot(&source, &[1, 2, 3], &directory),
        Err(ShotEditError::InvalidImage)
    );
    let _ = fs::remove_dir_all(directory);
    let _ = fs::remove_dir_all(outside);
}

#[test]
fn editor_windows_use_numbered_labels() {
    assert_eq!(editor_window_label(1), "editor-1");
    assert_eq!(editor_window_label(12), "editor-12");
    assert!(is_editor_label("editor"));
    assert!(is_editor_label("editor-1"));
    assert!(is_editor_label(editor_window_label(3).as_str()));
    assert!(!is_editor_label("main"));
    assert!(!is_editor_label("editorial"));
}

#[test]
fn lens_windows_use_numbered_labels() {
    assert_eq!(lens_window_label(1), "lens-1");
    assert_eq!(lens_window_label(12), "lens-12");
    assert!(is_lens_label("lens"));
    assert!(is_lens_label("lens-1"));
    assert!(is_lens_label(lens_window_label(3).as_str()));
    assert!(!is_lens_label("main"));
    assert!(!is_lens_label("lenses"));
}

#[test]
fn gallery_deletes_only_library_shots() {
    let root = temp_dir("delete");
    let day = root.join("2026-10-21");
    fs::create_dir_all(&day).unwrap();
    let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1];
    let shot = day.join("Screenshot-20261021-140000.png");
    fs::write(&shot, png).unwrap();
    let notes = root.join("notes.txt");
    fs::write(&notes, [1]).unwrap();
    assert_eq!(
        delete_library_shots(&[notes.clone()], &root),
        Err(ShotEditError::OutsideLibrary)
    );
    assert!(notes.exists());
    let outside = temp_dir("delete-out");
    let alien = outside.join("Screenshot-20261021-140000.png");
    fs::write(&alien, png).unwrap();
    assert_eq!(
        delete_library_shots(&[alien.clone()], &root),
        Err(ShotEditError::OutsideLibrary)
    );
    assert!(alien.exists());
    assert_eq!(
        delete_library_shots(&[root.join("Screenshot-missing.png")], &root),
        Err(ShotEditError::MissingSource)
    );
    assert_eq!(delete_library_shots(&[shot.clone()], &root).unwrap(), 1);
    assert!(!shot.exists());
    assert!(!day.exists());
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(outside);
}

#[test]
fn cleaner_deletes_only_stale_shots() {
    let directory = temp_dir("clean");
    let stale = directory.join("Screenshot-old.png");
    let fresh = directory.join("Screenshot-new.png");
    let other = directory.join("notes.txt");
    fs::write(&stale, [1]).unwrap();
    fs::write(&fresh, [2]).unwrap();
    fs::write(&other, [3]).unwrap();
    let now = SystemTime::now();
    set_age(&stale, now, Duration::from_secs(11 * 60));
    set_age(&fresh, now, Duration::from_secs(60));
    let deleted = delete_older_than(
        now,
        &directory,
        Duration::from_secs(10 * 60),
        (2099, 1, 1),
    );
    assert_eq!(deleted, 1);
    assert!(!stale.exists());
    assert!(fresh.exists());
    assert!(other.exists());
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn cleaner_removes_an_empty_past_day_only() {
    let directory = temp_dir("days");
    let old_day = directory.join("1999-01-01");
    let kept = directory.join("keep");
    fs::create_dir_all(&old_day).unwrap();
    fs::create_dir_all(&kept).unwrap();
    let stale = old_day.join("Screenshot-old.png");
    fs::write(&stale, [1]).unwrap();
    let now = SystemTime::now();
    set_age(&stale, now, Duration::from_secs(8 * 24 * 60 * 60));
    delete_older_than(
        now,
        &directory,
        Duration::from_secs(7 * 24 * 60 * 60),
        (2026, 10, 16),
    );
    assert!(!old_day.exists());
    assert!(kept.exists());
    let today = directory.join("2026-10-16");
    fs::create_dir_all(&today).unwrap();
    delete_older_than(
        now,
        &directory,
        Duration::from_secs(7 * 24 * 60 * 60),
        (2026, 10, 16),
    );
    assert!(today.exists());
    assert_eq!(CLEANUP_INTERVAL_MS, 3_600_000);
    assert_eq!(DEFAULT_RETENTION_DAYS, 7);
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn cleaner_uses_the_day_folder_not_mtime() {
    let directory = temp_dir("calendar");
    let recent = directory.join("2026-10-16");
    let expired = directory.join("2026-10-11");
    fs::create_dir_all(&recent).unwrap();
    fs::create_dir_all(&expired).unwrap();
    let kept = recent.join("Screenshot-kept.png");
    let dropped = expired.join("Screenshot-dropped.png");
    fs::write(&kept, [1]).unwrap();
    fs::write(&dropped, [2]).unwrap();
    let now = SystemTime::now();
    set_age(&kept, now, Duration::from_secs(30 * 24 * 60 * 60));
    let deleted = delete_older_than(
        now,
        &directory,
        Duration::from_secs(7 * 24 * 60 * 60),
        (2026, 10, 18),
    );
    assert_eq!(deleted, 1);
    assert!(kept.exists());
    assert!(!dropped.exists());
    assert!(!expired.exists());
    assert!(recent.exists());
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn cleaner_keeps_locked_shots_and_notes_keep_the_lock() {
    let root = temp_dir("lock-shots");
    let notes_dir = temp_dir("lock-notes");
    let expired = root.join("2026-10-01");
    fs::create_dir_all(&expired).unwrap();
    let locked = expired.join("Screenshot-locked.png");
    let open = expired.join("Screenshot-open.png");
    fs::write(&locked, [1]).unwrap();
    fs::write(&open, [2]).unwrap();
    let count =
        set_shots_locked(&[locked.clone()], &root, &notes_dir, true).unwrap();
    assert_eq!(count, 1);
    upsert_shot_note(&locked, &root, &notes_dir, "보관", &[]).unwrap();
    let notes = load_notes_from(&notes_dir);
    assert!(is_shot_locked(&locked, &root, &notes));
    assert!(!is_shot_locked(&open, &root, &notes));
    let mut gallery = list_gallery(&root);
    attach_shot_notes(&mut gallery.shots, &notes, &root);
    let shown = gallery
        .shots
        .iter()
        .find(|shot| shot.path.ends_with("Screenshot-locked.png"))
        .unwrap();
    assert!(shown.locked);
    assert_eq!(shown.memo, "보관");
    let deleted = delete_unlocked_older_than(
        SystemTime::now(),
        &root,
        Duration::from_secs(7 * 24 * 60 * 60),
        (2026, 10, 18),
        &notes,
    );
    assert_eq!(deleted, 1);
    assert!(locked.exists());
    assert!(!open.exists());
    assert!(expired.exists());
    upsert_shot_note(&locked, &root, &notes_dir, "", &[]).unwrap();
    assert!(load_notes_from(&notes_dir).values().all(|note| note.locked));
    set_shots_locked(&[locked.clone()], &root, &notes_dir, false).unwrap();
    assert!(load_notes_from(&notes_dir).is_empty());
    assert!(set_shots_locked(&[], &root, &notes_dir, true).is_err());
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(notes_dir);
}

#[test]
fn legacy_temp_shots_move_into_the_app_folder() {
    let legacy = temp_dir("legacy-shots");
    let current = temp_dir("current-shots");
    let day = legacy.join("2026-10-17");
    fs::create_dir_all(&day).unwrap();
    let shot = day.join("Screenshot-moved.png");
    fs::write(&shot, [1]).unwrap();
    let loose = legacy.join("Screenshot-loose.png");
    fs::write(&loose, [2]).unwrap();
    fs::write(legacy.join("notes.txt"), [3]).unwrap();
    adopt_legacy_shots(&legacy, &current);
    assert!(
        current
            .join("2026-10-17")
            .join("Screenshot-moved.png")
            .is_file()
    );
    assert!(current.join("Screenshot-loose.png").is_file());
    assert!(legacy.join("notes.txt").is_file());
    assert!(!shot.exists());
    let _ = fs::remove_dir_all(legacy);
    let _ = fs::remove_dir_all(current);
}

#[test]
fn retention_and_culture_files() {
    let directory = temp_dir("settings");
    let retention = directory.join("retention.txt");
    assert_eq!(read_retention(&retention), DEFAULT_RETENTION_DAYS);
    write_retention(&retention, 14).unwrap();
    assert_eq!(read_retention(&retention), 14);
    assert_eq!(fs::read_to_string(&retention).unwrap(), "14");
    assert_eq!(normalize_day_text(""), 7);
    assert_eq!(normalize_day_text("soon"), 7);
    assert_eq!(normalize_day_text("0"), 7);
    assert_eq!(normalize_day_text("-3"), 7);
    assert_eq!(normalize_day_text("99999"), 3650);
    assert_eq!(normalize_day_text(" 30 "), 30);
    let culture = directory.join("culture.txt");
    assert_eq!(agsnap::strings::normalize_culture(""), "");
    fs::create_dir_all(&directory).unwrap();
    fs::write(&culture, "ko").unwrap();
    assert_eq!(
        agsnap::strings::normalize_culture(
            &fs::read_to_string(&culture).unwrap()
        ),
        "ko"
    );
    assert_eq!(agsnap::strings::normalize_culture("en-US"), "en");
    assert_eq!(agsnap::strings::normalize_culture("fr"), "");
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn strings_fall_back_to_english() {
    assert_eq!(
        text(UiLanguage::Korean, TextId::MenuOpenFolder),
        "캡처 폴더"
    );
    assert_eq!(
        text(UiLanguage::English, TextId::MenuOpenFolder),
        "Capture folder"
    );
    assert_eq!(text(UiLanguage::Korean, TextId::MenuGallery), "스냅 갤러리");
    assert_eq!(
        text(UiLanguage::Korean, TextId::MenuShortcut),
        "스냅샷 단축키"
    );
    assert_eq!(
        text(UiLanguage::English, TextId::MenuShortcut),
        "Snapshot shortcut"
    );
    assert_eq!(normalize_theme(" Light "), "light");
    assert_eq!(normalize_theme(" Flat "), "flat");
    assert_eq!(normalize_theme("material"), "material");
    assert_eq!(normalize_theme("fluent"), "");
    assert_eq!(normalize_theme("glass"), "glass");
    assert_eq!(normalize_theme("skeuo"), "skeuo");
    assert_eq!(normalize_theme("neu"), "neu");
    assert_eq!(normalize_theme("clay"), "clay");
    assert_eq!(normalize_theme("brutal"), "brutal");
    assert_eq!(normalize_theme("liquid"), "liquid");
    assert_eq!(normalize_theme("icon3d"), "icon3d");
    assert_eq!(normalize_theme("nope"), "");
    assert_eq!(text(UiLanguage::Korean, TextId::ThemeSkeuo), "스큐어모피즘");
    assert_eq!(
        text(UiLanguage::English, TextId::ThemeLiquid),
        "Liquid Glass"
    );
    assert_eq!(text(UiLanguage::Korean, TextId::PanelClose), "접기");
    assert_eq!(text(UiLanguage::Korean, TextId::CaptionLabel), "날짜 크기");
    assert_eq!(text(UiLanguage::English, TextId::CaptionLabel), "Date size");
    assert_eq!(
        text(UiLanguage::Korean, TextId::RetentionTitle),
        "지난 캡처 삭제"
    );
    assert_eq!(
        text(UiLanguage::English, TextId::RetentionTitle),
        "Delete old shots"
    );
    assert_eq!(text(UiLanguage::Korean, TextId::PeekOneLabel), "호버 확대");
    assert_eq!(text(UiLanguage::English, TextId::PeekScaleMax), "Max");
    assert_eq!(
        text(UiLanguage::Korean, TextId::EditImage),
        "이미지 편집..."
    );
    assert_eq!(text(UiLanguage::Korean, TextId::MemoImage), "메모...");
    assert_eq!(
        text(UiLanguage::Korean, TextId::MenuMemo),
        "태그/메모(T)..."
    );
    assert_eq!(text(UiLanguage::Korean, TextId::MenuCopy), "복사(C)");
    assert_eq!(text(UiLanguage::Korean, TextId::MenuMdCopy), "MD 복사(M)");
    assert_eq!(text(UiLanguage::Korean, TextId::MenuMdSave), "MD 저장(S)");
    assert_eq!(text(UiLanguage::Korean, TextId::MenuLens), "돋보기(V)...");
    assert_eq!(text(UiLanguage::Korean, TextId::MenuEdit), "편집(E)...");
    assert_eq!(text(UiLanguage::Korean, TextId::MenuDelete), "삭제(D)...");
    assert_eq!(
        text(UiLanguage::Korean, TextId::SearchPlaceholder),
        "태그·메모 검색"
    );
    assert_eq!(
        text(UiLanguage::English, TextId::SearchPlaceholder),
        "Search tags or memo"
    );
    assert_eq!(
        text(UiLanguage::English, TextId::EditImage),
        "Edit image..."
    );
    assert_eq!(
        text(UiLanguage::Korean, TextId::DeleteImage),
        "이미지 삭제..."
    );
    assert_eq!(
        text(UiLanguage::English, TextId::DeleteImage),
        "Delete image..."
    );
    assert!(text(UiLanguage::Korean, TextId::EditorHint).contains("Ctrl+S"));
    assert_eq!(save_prompt_choice(6), "save");
    assert_eq!(save_prompt_choice(7), "discard");
    assert_eq!(save_prompt_choice(2), "cancel");
    assert_eq!(
        text(UiLanguage::Korean, TextId::EditorUnsaved),
        "변경한 내용을 저장할까?"
    );
    let directory = temp_dir("panel");
    let path = directory.join("panel.txt");
    assert!(read_panel_open(&path));
    write_panel_open(&path, false).unwrap();
    assert!(!read_panel_open(&path));
    write_panel_open(&path, true).unwrap();
    assert!(read_panel_open(&path));
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn balloon_forgets_a_plain_notice() {
    let directory = temp_dir("balloon");
    let path = directory.join("shot.png");
    fs::create_dir_all(&directory).unwrap();
    fs::write(&path, [1]).unwrap();
    let mut shot = BalloonShot::default();
    shot.remember(Some(path.clone()));
    assert_eq!(shot.path_to_open(), Some(path.as_path()));
    shot.remember(None);
    assert!(shot.path_to_open().is_none());
    shot.remember(Some(directory.join("missing.png")));
    assert!(shot.path_to_open().is_none());
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn gesture_report_stays_on_one_line() {
    assert_eq!(format_gesture(3, 4, None), "gesture miss point=3,4");
    let hit = WindowHit {
        handle: 0x2A,
        bounds: Rect::from_xywh(1, 2, 3, 4),
        class_name: "Button".to_string(),
        text: "A\r\nB".to_string(),
    };
    let actual = format_gesture(8, 9, Some(&hit));
    assert!(!actual.contains('\n'));
    assert!(actual.contains("hwnd=0x2A"));
    assert!(actual.contains("class=Button"));
    assert!(actual.contains("text=A B"));
    assert!(actual.contains("rect=1,2,3,4"));
    assert!(actual.contains("point=8,9"));
    let long = WindowHit {
        handle: 1,
        bounds: Rect::from_xywh(0, 0, 1, 1),
        class_name: "Static".to_string(),
        text: "가".repeat(50),
    };
    let truncated = format_gesture(0, 0, Some(&long));
    assert!(truncated.contains(&format!("text={}", "가".repeat(40))));
    assert!(!truncated.contains(&"가".repeat(41)));
}

#[test]
fn changelog_matches_the_package_version() {
    let executable = std::env::current_exe().unwrap();
    let path = executable.parent().unwrap().join("CHANGELOG.md");
    assert!(path.is_file(), "missing {}", path.display());
    let history = read_history_text(&path, "missing");
    assert_eq!(first_heading(&history), format!("## {APP_VERSION}"));
    assert!(!APP_VERSION.contains('+'));
}

#[test]
fn gallery_lists_newest_shots_and_days() {
    let directory = temp_dir("gallery");
    let older = directory.join("2026-10-01");
    let newer = directory.join("2026-10-16");
    fs::create_dir_all(&older).unwrap();
    fs::create_dir_all(&newer).unwrap();
    let old_shot = older.join("Screenshot-old.png");
    let new_shot = newer.join("Screenshot-new.png");
    let note = newer.join("notes.txt");
    fs::write(&old_shot, [1]).unwrap();
    fs::write(&new_shot, [2]).unwrap();
    fs::write(&note, [3]).unwrap();
    let now = SystemTime::now();
    set_age(&old_shot, now, Duration::from_secs(3600));
    set_age(&new_shot, now, Duration::from_secs(60));
    let gallery = list_gallery(&directory);
    assert_eq!(
        gallery.days,
        vec!["2026-10-16".to_string(), "2026-10-01".to_string()]
    );
    assert_eq!(gallery.shots.len(), 2);
    assert!(gallery.shots[0].path.ends_with("Screenshot-new.png"));
    assert_eq!(gallery.shots[0].day, "2026-10-16");
    let edited = older.join("Modify_Screenshot-old.png");
    fs::write(&edited, [4]).unwrap();
    set_age(&edited, now, Duration::from_secs(1));
    let gallery = list_gallery(&directory);
    assert_eq!(gallery.shots.len(), 3);
    assert_eq!(gallery.shots[0].day, "2026-10-16");
    assert_eq!(gallery.shots[1].day, "2026-10-01");
    assert!(gallery.shots[1].path.ends_with("Modify_Screenshot-old.png"));
    assert_eq!(gallery.shots[2].day, "2026-10-01");
    assert!(is_gallery_window_title("AgSnapTool"));
    assert!(is_gallery_window_title("AgSnapTool — lens"));
    assert!(!is_gallery_window_title("Other"));
    assert!(is_message_window_class("AgSnapMessage"));
    assert_eq!(
        taken_text("Screenshot-20261019-175301.png"),
        "2026-10-19 17:53:01"
    );
    assert_eq!(
        taken_text("Screenshot-20261019-175301-2.png"),
        "2026-10-19 17:53:01"
    );
    assert!(taken_text("Screenshot-new.png").is_empty());
    assert_eq!(
        caption_clock("Screenshot-20261019-175301.png", 1123),
        "2026-10-19 17:53:01.123"
    );
    assert_eq!(normalize_tilt(40), 15);
    assert_eq!(normalize_tilt(-2), 0);
    assert_eq!(normalize_tape_width(200), 120);
    assert_eq!(normalize_tape_width(10), 24);
    assert_eq!(normalize_tape_height(99), 48);
    assert_eq!(normalize_tape_height(1), 8);
    assert_eq!(normalize_ornament("pin"), "pin");
    assert_eq!(normalize_ornament(" Tape "), "tape");
    assert_eq!(normalize_ornament("nope"), "tape");
    assert_eq!(normalize_pin_size(10), 20);
    assert_eq!(normalize_pin_size(99), 72);
    assert_eq!(normalize_pin_offset(-80), -40);
    assert_eq!(normalize_pin_offset(80), 40);
    assert_eq!(text(UiLanguage::Korean, TextId::TapeLabel), "꾸미기");
    assert_eq!(text(UiLanguage::Korean, TextId::OrnamentPin), "핀고정");
    assert_eq!(text(UiLanguage::Korean, TextId::PinSizeLabel), "핀 크기");
    assert_eq!(text(UiLanguage::Korean, TextId::PinOffsetLabel), "핀 높이");
    let tilt = directory.join("tilt.txt");
    let tape = directory.join("tape.txt");
    write_tilt(&tilt, 99).unwrap();
    assert_eq!(read_tilt(&tilt), 15);
    assert_eq!(read_tilt(&directory.join("missing.txt")), 3);
    write_tape_visible(&tape, false).unwrap();
    assert!(!read_tape_visible(&tape));
    assert!(read_tape_visible(&directory.join("missing.txt")));
    let polaroid = directory.join("polaroid.txt");
    assert!(read_polaroid(&directory.join("missing.txt")));
    write_polaroid(&polaroid, false).unwrap();
    assert!(!read_polaroid(&polaroid));
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn settings_live_in_one_json_file() {
    let current = temp_dir("json-settings");
    let legacy = temp_dir("json-legacy");
    write_modifiers(
        &legacy.join("modifiers.txt"),
        Modifiers {
            control: true,
            shift: false,
            alt: false,
        },
    )
    .unwrap();
    write_retention(&legacy.join("retention.txt"), 21).unwrap();
    fs::write(legacy.join("culture.txt"), "ko").unwrap();
    fs::write(legacy.join("theme.txt"), "dark").unwrap();
    write_panel_open(&legacy.join("panel.txt"), false).unwrap();
    write_tilt(&legacy.join("tilt.txt"), 9).unwrap();
    write_tape_visible(&legacy.join("tape.txt"), false).unwrap();
    write_polaroid(&legacy.join("polaroid.txt"), false).unwrap();
    let migrated = load_settings_from(&current, &legacy);
    assert!(migrated.control);
    assert!(!migrated.shift);
    assert_eq!(migrated.retention_days, 21);
    assert_eq!(migrated.language, "ko");
    assert_eq!(migrated.theme, "dark");
    assert!(!migrated.panel_open);
    assert_eq!(migrated.tilt, 9);
    assert!(!migrated.tape_visible);
    assert_eq!(migrated.tape_width, DEFAULT_TAPE_WIDTH);
    assert_eq!(migrated.tape_height, DEFAULT_TAPE_HEIGHT);
    assert!(!migrated.polaroid);
    assert!(migrated.delete_old);
    assert_eq!(migrated.editor_width, DEFAULT_EDITOR_WIDTH);
    assert_eq!(migrated.editor_height, DEFAULT_EDITOR_HEIGHT);
    assert_eq!(migrated.editor_x, None);
    assert_eq!(migrated.main_width, DEFAULT_MAIN_WIDTH);
    assert_eq!(migrated.main_height, DEFAULT_MAIN_HEIGHT);
    assert_eq!(migrated.lens_width, DEFAULT_LENS_WIDTH);
    assert_eq!(migrated.lens_height, DEFAULT_LENS_HEIGHT);
    assert_eq!(migrated.gallery_zoom, DEFAULT_GALLERY_ZOOM);
    assert_eq!(migrated.caption_size, DEFAULT_CAPTION_SIZE);
    assert!(migrated.peek_one);
    assert!(migrated.peek_two);
    assert_eq!(migrated.peek_one_delay, DEFAULT_PEEK_DELAY);
    assert_eq!(migrated.peek_one_scale, DEFAULT_PEEK_ONE_SCALE);
    assert_eq!(migrated.peek_two_scale, DEFAULT_PEEK_TWO_SCALE);
    assert_eq!(normalize_editor_width(200), 640);
    assert_eq!(normalize_editor_height(10_001), 10_000);
    assert_eq!(normalize_main_width(100), 760);
    assert_eq!(normalize_main_height(10_001), 10_000);
    assert_eq!(normalize_lens_width(100), 480);
    assert_eq!(normalize_lens_height(10_001), 10_000);
    assert!(is_gallery_day_break(None, "2026-10-22"));
    assert!(!is_gallery_day_break(Some("2026-10-22"), "2026-10-22"));
    assert!(is_gallery_day_break(Some("2026-10-21"), "2026-10-22"));
    assert_eq!(window_role_from_label("main"), Some(WindowRole::Main));
    assert_eq!(window_role_from_label("editor-2"), Some(WindowRole::Editor));
    assert_eq!(window_role_from_label("lens-4"), Some(WindowRole::Lens));
    assert!(!has_window_position(None, Some(12)));
    assert!(has_window_position(Some(40), Some(80)));
    assert_eq!(normalize_gallery_zoom(80), 140);
    assert_eq!(normalize_gallery_zoom(999), 400);
    assert_eq!(normalize_caption_size(3), 8);
    assert_eq!(normalize_caption_size(80), 36);
    assert_eq!(normalize_peek_delay(10), 50);
    assert_eq!(normalize_peek_scale("nope"), "1.5");
    assert_eq!(normalize_peek_scale("1.2"), "1.2");
    assert_eq!(normalize_peek_scale("1.3"), "1.3");
    assert_eq!(
        peek_scale_options_after("1.2"),
        vec!["1.3", "1.5", "2.0", "2.5", "3.0", "3.5", "4.0", "max"]
    );
    assert_eq!(normalize_peek_two_scale("2.0", "1.5"), "2.5");
    assert_eq!(peek_scale_options_after("3.5"), vec!["4.0", "max"]);
    assert!(peek_scale_options_after("max").is_empty());
    let mut stored = Settings::default();
    stored.tilt = 4;
    stored.tape_width = 80;
    stored.tape_height = 30;
    stored.ornament = "pin".to_string();
    stored.pin_size = 48;
    stored.pin_offset = -12;
    stored.delete_old = false;
    stored.editor_width = 1280;
    stored.editor_height = 800;
    stored.editor_x = Some(120);
    stored.editor_y = Some(64);
    stored.main_width = 1400;
    stored.main_height = 900;
    stored.main_x = Some(32);
    stored.main_y = Some(48);
    stored.lens_width = 800;
    stored.lens_height = 600;
    stored.lens_x = Some(200);
    stored.lens_y = Some(160);
    apply_window_placement(&mut stored, WindowRole::Lens, 210, 170, 820, 610);
    stored.gallery_zoom = 280;
    stored.caption_size = 18;
    stored.peek_one = false;
    stored.peek_two = true;
    stored.peek_one_delay = 250;
    stored.peek_two_delay = 800;
    stored.peek_one_scale = "2.0".to_string();
    stored.peek_two_scale = "max".to_string();
    stored.language = "en".to_string();
    save_settings_to(&current, &stored).unwrap();
    fs::write(current.join("tilt.txt"), "15").unwrap();
    save_settings_to(&current, &stored).unwrap();
    assert!(!current.join("tilt.txt").exists());
    let json = fs::read_to_string(current.join(SETTINGS_FILE)).unwrap();
    assert!(json.contains("\"tilt\": 4"));
    let loaded = load_settings_from(&current, &legacy);
    assert_eq!(loaded.tilt, 4);
    assert_eq!(loaded.tape_width, 80);
    assert_eq!(loaded.tape_height, 30);
    assert_eq!(loaded.ornament, "pin");
    assert_eq!(loaded.pin_size, 48);
    assert_eq!(loaded.pin_offset, -12);
    assert!(!loaded.delete_old);
    fs::write(
        current.join(SETTINGS_FILE),
        "{\n  \"keep_shots\": false\n}\n",
    )
    .unwrap();
    let aliased = load_settings_from(&current, &legacy);
    assert!(!aliased.delete_old);
    assert_eq!(loaded.editor_width, 1280);
    assert_eq!(loaded.editor_height, 800);
    assert_eq!(loaded.editor_x, Some(120));
    assert_eq!(loaded.editor_y, Some(64));
    assert_eq!(loaded.main_width, 1400);
    assert_eq!(loaded.main_height, 900);
    assert_eq!(loaded.main_x, Some(32));
    assert_eq!(loaded.main_y, Some(48));
    assert_eq!(loaded.lens_width, 820);
    assert_eq!(loaded.lens_height, 610);
    assert_eq!(loaded.lens_x, Some(210));
    assert_eq!(loaded.lens_y, Some(170));
    assert_eq!(loaded.gallery_zoom, 280);
    assert_eq!(loaded.caption_size, 18);
    assert!(!loaded.peek_one);
    assert!(loaded.peek_two);
    assert_eq!(loaded.peek_one_delay, 250);
    assert_eq!(loaded.peek_two_delay, 800);
    assert_eq!(loaded.peek_one_scale, "2.0");
    assert_eq!(loaded.peek_two_scale, "max");
    assert_eq!(loaded.language, "en");
    assert_eq!(loaded.retention_days, DEFAULT_RETENTION_DAYS);
    let _ = fs::remove_dir_all(current);
    let _ = fs::remove_dir_all(legacy);
}

#[test]
fn shot_notes_save_copy_search_and_delete() {
    assert_eq!(normalize_memo("  회의  "), "회의");
    assert_eq!(
        normalize_tags(&[
            "견적".into(),
            " #견적 ".into(),
            "##A사".into(),
            "".into()
        ]),
        vec!["#견적".to_string(), "#a사".to_string()]
    );
    assert_eq!(default_shot_tags("정보창"), vec!["#정보창".to_string()]);
    assert_eq!(default_shot_tags("  A\r\nB  "), vec!["#a b".to_string()]);
    assert!(default_shot_tags("   ").is_empty());
    assert_eq!(
        default_shot_tags(&"가".repeat(50)),
        vec![format!("#{}", "가".repeat(40))]
    );
    let root = temp_dir("notes-shots");
    let notes_dir = temp_dir("notes-store");
    let day = root.join("2026-10-23");
    fs::create_dir_all(&day).unwrap();
    let source = day.join("Screenshot-20261023-100000.png");
    fs::write(&source, [0x89, 0x50, 0x4E, 0x47]).unwrap();
    let note = upsert_shot_note(
        &source,
        &root,
        &notes_dir,
        " 회의 ",
        &["견적".into(), "A사".into(), "견적".into()],
    )
    .unwrap();
    assert_eq!(note.memo, "회의");
    assert_eq!(note.tags, vec!["#견적", "#a사"]);
    assert!(notes_dir.join(NOTES_FILE).is_file());
    let mut gallery = list_gallery(&root);
    attach_shot_notes(&mut gallery.shots, &load_notes_from(&notes_dir), &root);
    assert_eq!(gallery.shots[0].memo, "회의");
    assert!(shot_matches_query(&gallery.shots[0], "견적"));
    assert!(shot_matches_query(&gallery.shots[0], "2026-10-23"));
    assert!(!shot_matches_query(&gallery.shots[0], "없는말"));
    assert!(!shot_matches_query(&gallery.shots[0], "o"));
    assert!(!shot_matches_query(&gallery.shots[0], "screenshot"));
    let edited = day.join("Modify_Screenshot-20261023-100000.png");
    fs::write(&edited, [0x89, 0x50, 0x4E, 0x47]).unwrap();
    copy_shot_note(&source, &edited, &root, &notes_dir).unwrap();
    let mut gallery = list_gallery(&root);
    attach_shot_notes(&mut gallery.shots, &load_notes_from(&notes_dir), &root);
    assert!(gallery.shots.iter().all(|shot| shot.memo == "회의"));
    remove_shot_notes(&[source.clone()], &root, &notes_dir).unwrap();
    let leftover = load_notes_from(&notes_dir);
    assert_eq!(leftover.len(), 1);
    assert_eq!(tag_query_prefix("ag"), None);
    assert_eq!(tag_query_prefix("#ag"), Some("ag".into()));
    assert_eq!(
        catalog_tags(&["견적".into(), "#A사".into(), "견적".into()]),
        vec!["#a사".to_string(), "#견적".to_string()]
    );
    assert_eq!(
        filter_tag_suggestions(
            &["#agent".into(), "#견적".into(), "agent".into()],
            "#ag"
        ),
        vec!["#agent".to_string()]
    );
    assert_eq!(
        filter_tag_suggestions(&["#agent".into(), "#견적".into()], "#"),
        vec!["#agent".to_string(), "#견적".to_string()]
    );
    let extra = day.join("Screenshot-20261023-110000.png");
    fs::write(&extra, [0x89, 0x50, 0x4E, 0x47]).unwrap();
    upsert_shot_notes(
        &[source.clone(), extra.clone()],
        &root,
        &notes_dir,
        "공유",
        &["공통".into()],
    )
    .unwrap();
    let stored = load_notes_from(&notes_dir);
    assert_eq!(stored.len(), 3);
    assert!(stored.values().any(|note| note.memo == "공유"));
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(notes_dir);
}

#[test]
fn markdown_uses_ocr_lines_and_pack_notices() {
    assert!(is_ocr_language_tag("ko-KR", "ko"));
    assert!(is_ocr_language_tag("en", "en"));
    assert!(!is_ocr_language_tag("kok", "ko"));
    let empty = ocr_pack_status(&[]);
    assert!(!empty.can_run);
    assert!(
        format_ocr_notice(UiLanguage::Korean, &empty)
            .contains("OCR 언어가 없습니다")
    );
    let korean_only = ocr_pack_status(&["ko-KR".into()]);
    assert!(korean_only.has_korean);
    assert!(!korean_only.has_english);
    assert!(
        format_ocr_notice(UiLanguage::Korean, &korean_only)
            .contains("영어 OCR은 필수는 아닙니다")
    );
    assert_eq!(
        preferred_ocr_tag(&["en-US".into(), "ko-KR".into()]),
        Some("ko-KR".into())
    );
    let page = markdown_from_ocr("shot.png", &["  회의 ".into(), "".into()]);
    assert_eq!(page, "![](shot.png)\n\n회의\n");
    assert_eq!(join_markdown_blocks(&["a".into(), "b".into()]), "a\n\nb");
    assert_eq!(
        markdown_sidecar_path(std::path::Path::new(r"C:\shots\a.png")),
        std::path::PathBuf::from(r"C:\shots\a.md")
    );
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "agsnap-{name}-{}",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn set_age(path: &std::path::Path, now: SystemTime, age: Duration) {
    let written = now.checked_sub(age).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(written).unwrap();
}

#[test]
fn test_mode_only_changes_mutex_and_cleanup_interval() {
    assert_eq!(instance_mutex_name(false), INSTANCE_MUTEX_NAME);
    assert_eq!(
        instance_mutex_name(true),
        format!("{INSTANCE_MUTEX_NAME}.test")
    );
    assert_eq!(cleanup_interval_ms(false, Some("500")), CLEANUP_INTERVAL_MS);
    assert_eq!(cleanup_interval_ms(true, None), CLEANUP_INTERVAL_MS);
    assert_eq!(cleanup_interval_ms(true, Some("1500")), 1500);
    assert_eq!(cleanup_interval_ms(true, Some("5")), 200);
    assert_eq!(cleanup_interval_ms(true, Some("x")), CLEANUP_INTERVAL_MS);
}
