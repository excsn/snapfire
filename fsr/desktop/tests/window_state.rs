//! The window opens where and as large as it was when it last closed.

use std::path::PathBuf;

use snapfire_fsr_desktop::{Length, Screen, WindowSize, WindowState};

fn scratch(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-window-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

const LAPTOP: Screen = Screen { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 };
const BESIDE: Screen = Screen { x: 1512.0, y: 0.0, width: 2560.0, height: 1440.0 };

#[test]
fn the_window_state_is_kept_in_the_data_directory_and_read_back() {
  let dir = scratch("keep");
  assert_eq!(WindowState::load(&dir), None, "nothing kept yet");
  let state = WindowState { x: 40.0, y: 60.0, width: 1400.0, height: 900.0 };
  state.save(&dir).unwrap();
  assert_eq!(WindowState::load(&dir), Some(state));
  std::fs::write(dir.join("window.json"), "not json").unwrap();
  assert_eq!(WindowState::load(&dir), None, "a damaged file is ignored");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_window_on_a_screen_opens_where_it_was() {
  let state = WindowState { x: 1600.0, y: 100.0, width: 1300.0, height: 800.0 };
  assert_eq!(state.placed(&[LAPTOP, BESIDE]), (Some((1600.0, 100.0)), (1300.0, 800.0)));
}

#[test]
fn a_window_whose_screen_is_gone_keeps_its_size_and_lets_the_system_place_it() {
  let state = WindowState { x: 1600.0, y: 100.0, width: 1300.0, height: 800.0 };
  assert_eq!(state.placed(&[LAPTOP]), (None, (1300.0, 800.0)));
}

#[test]
fn a_window_larger_than_every_screen_is_made_to_fit_the_largest() {
  let state = WindowState { x: 0.0, y: 0.0, width: 4000.0, height: 3000.0 };
  assert_eq!(state.placed(&[LAPTOP]), (Some((0.0, 0.0)), (1512.0, 982.0)));
}

#[test]
fn a_window_too_small_to_use_opens_at_the_smallest_usable_size() {
  let state = WindowState { x: 10.0, y: 10.0, width: 20.0, height: 0.0 };
  let (_, size) = state.placed(&[LAPTOP]);
  assert_eq!(size, (WindowState::MIN_WIDTH, WindowState::MIN_HEIGHT));
}

#[test]
fn a_kept_size_below_the_windows_minimum_opens_at_the_minimum() {
  let size = WindowSize { width: Length::Pixels(1300.0), height: Length::Pixels(700.0), min_width: Some(1300.0), min_height: Some(700.0), ..WindowSize::default() };
  let state = WindowState { x: 0.0, y: 0.0, width: 900.0, height: 500.0 };
  assert_eq!(size.opening(Some(state), &[LAPTOP], Some(LAPTOP)), (Some((0.0, 0.0)), (1300.0, 700.0)));
  assert_eq!(size.opening(None, &[LAPTOP], Some(LAPTOP)), (None, (1300.0, 700.0)));
}

const WIDE: Screen = Screen { x: 0.0, y: 0.0, width: 2000.0, height: 1000.0 };

#[test]
fn a_share_of_the_screen_opens_at_that_share_of_the_main_screen() {
  let size = WindowSize { width: Length::Percent(90.0), height: Length::Percent(80.0), ..WindowSize::default() };
  assert_eq!(size.opening(None, &[LAPTOP, WIDE], Some(WIDE)), (None, (1800.0, 800.0)));
}

#[test]
fn a_centered_window_opens_in_the_middle_of_the_main_screen() {
  let size = WindowSize { width: Length::Percent(90.0), height: Length::Percent(90.0), center: true, ..WindowSize::default() };
  assert_eq!(size.opening(None, &[LAPTOP, BESIDE], Some(BESIDE)), (Some((1512.0 + 128.0, 72.0)), (2304.0, 1296.0)));
  let fixed = WindowSize { center: true, ..WindowSize::default() };
  assert_eq!(fixed.opening(None, &[LAPTOP], Some(LAPTOP)), (Some((116.0, 91.0)), (1280.0, 800.0)));
}

#[test]
fn a_kept_place_wins_over_the_configured_size_and_center() {
  let size = WindowSize { width: Length::Percent(90.0), height: Length::Percent(90.0), center: true, ..WindowSize::default() };
  let kept = WindowState { x: 40.0, y: 60.0, width: 1000.0, height: 700.0 };
  assert_eq!(size.opening(Some(kept), &[LAPTOP], Some(LAPTOP)), (Some((40.0, 60.0)), (1000.0, 700.0)));
}

#[test]
fn a_window_that_does_not_remember_opens_at_the_configured_size_every_time() {
  let size = WindowSize { width: Length::Percent(50.0), height: Length::Percent(50.0), center: true, remember: false, ..WindowSize::default() };
  let kept = WindowState { x: 40.0, y: 60.0, width: 1000.0, height: 700.0 };
  assert_eq!(size.opening(Some(kept), &[WIDE], Some(WIDE)), (Some((500.0, 250.0)), (1000.0, 500.0)));
}

#[test]
fn a_share_with_no_screen_known_opens_at_the_default_size() {
  let size = WindowSize { width: Length::Percent(90.0), height: Length::Percent(90.0), center: true, ..WindowSize::default() };
  assert_eq!(size.opening(None, &[], None), (None, (1280.0, 800.0)));
}
