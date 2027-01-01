use super::*;

fn sleeper() -> Sleeper {
    Sleeper::new(Settings {
        wake_timeout: 120.0,
        miss_threshold: 3.0,
    })
}

#[test]
fn starts_off() {
    assert_eq!(sleeper().state(), State::Off);
}

#[test]
fn wakes_on_the_first_heartbeat() {
    let mut s = sleeper();
    assert_eq!(s.wake_requested(0.0), State::Waking);
    assert_eq!(s.heartbeat(30.0, None), State::On);
}

#[test]
fn a_heartbeat_alone_turns_it_on() {
    assert_eq!(sleeper().heartbeat(0.0, None), State::On);
}

#[test]
fn waking_fails_at_the_timeout() {
    let mut s = sleeper();
    s.wake_requested(0.0);
    s.check_timeouts(119.9);
    assert_eq!(s.state(), State::Waking);
    s.check_timeouts(120.0);
    assert_eq!(s.state(), State::Failed);
}

#[test]
fn a_failed_wake_can_be_retried_or_recover() {
    let mut s = sleeper();
    s.wake_requested(0.0);
    s.check_timeouts(120.0);
    assert_eq!(s.wake_requested(130.0), State::Waking);
    s.check_timeouts(250.0);
    assert_eq!(s.state(), State::Failed);
    assert_eq!(s.heartbeat(260.0, None), State::On);
}

#[test]
fn another_wake_restarts_the_timeout() {
    let mut s = sleeper();
    s.wake_requested(0.0);
    s.wake_requested(100.0);
    s.check_timeouts(219.0);
    assert_eq!(s.state(), State::Waking);
    s.check_timeouts(220.0);
    assert_eq!(s.state(), State::Failed);
}

#[test]
fn waking_a_running_sleeper_changes_nothing() {
    let mut s = sleeper();
    s.heartbeat(0.0, None);
    assert_eq!(s.wake_requested(10.0), State::On);
}

#[test]
fn off_after_the_missed_heartbeats() {
    let mut s = sleeper();
    s.heartbeat(0.0, None);
    s.check_timeouts(180.0);
    assert_eq!(s.state(), State::On);
    s.check_timeouts(180.1);
    assert_eq!(s.state(), State::Off);
}

#[test]
fn heartbeats_right_after_a_suspend_are_ignored() {
    let mut s = sleeper();
    s.heartbeat(0.0, None);
    s.suspend_requested(10.0);
    assert_eq!(s.state(), State::Off);
    assert_eq!(s.heartbeat(29.9, None), State::Off);
    assert_eq!(s.heartbeat(30.0, None), State::On);
}

#[test]
fn a_refused_suspend_leaves_it_on() {
    let mut s = sleeper();
    s.heartbeat(0.0, None);
    s.suspend_requested(10.0);
    s.suspend_refused(14.0);
    assert_eq!(s.state(), State::On);
    assert_eq!(s.heartbeat(15.0, None), State::On);
}

#[test]
fn a_wake_ends_the_suspend_window() {
    let mut s = sleeper();
    s.suspend_requested(0.0);
    s.wake_requested(1.0);
    assert_eq!(s.heartbeat(2.0, None), State::On);
}

#[test]
fn the_sleeper_sets_the_interval() {
    let mut s = sleeper();
    s.heartbeat(0.0, Some(100.0));
    s.check_timeouts(300.0);
    assert_eq!(s.state(), State::On);
    s.check_timeouts(300.1);
    assert_eq!(s.state(), State::Off);

    // The last one stays, and an ignored heartbeat can still change it.
    s.suspend_requested(400.0);
    assert_eq!(s.heartbeat(419.9, Some(10.0)), State::Off);
    assert_eq!(s.heartbeat(420.0, None), State::On);
    s.check_timeouts(450.0);
    assert_eq!(s.state(), State::On);
    s.check_timeouts(450.1);
    assert_eq!(s.state(), State::Off);
}
