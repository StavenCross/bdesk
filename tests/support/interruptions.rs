use super::*;
#[test]
#[ignore = "requires disposable user unit and staged desktop components"]
fn save_lost_after_dispatch() {
    exercise(Failure::LostReply);
}
#[test]
#[ignore = "requires disposable user unit and staged desktop components"]
fn crash_before_save_acknowledgement() {
    exercise(Failure::ClientCrash);
}
#[test]
#[ignore = "disposable fixture service and its own Xvfb only"]
fn private_display_loss() {
    exercise(Failure::Display);
}
#[test]
#[ignore = "modifier held on disposable Xvfb"]
fn private_display_loss_during_viewer_takeover() {
    exercise(Failure::Held);
}
#[test]
#[ignore = "temporary suspension of this test service’s Xvfb only"]
fn private_cli_stop() {
    exercise(Failure::Frozen);
}
#[test]
#[ignore = "only the private fixture Openbox child"]
fn private_manager_loss() {
    exercise(Failure::Manager);
}
#[test]
#[ignore = "only the isolated service registry with an unsaved KWrite draft"]
fn private_registry_loss() {
    exercise(Failure::Registry);
}

#[test]
#[ignore = "delay only the private fixture bus during launch"]
fn takeover_during_launch() {
    exercise(Failure::Launch);
}
