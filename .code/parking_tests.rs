use super::*;
#[test]
fn 重开窗口后拒绝迟到的释放请求() {
    let mut state = Pending::default();
    state.hide();
    let old = state.generation;
    assert!(!state.valid(old));
    state.deadline = None;
    assert!(state.valid(old));
    state.show();
    assert!(!state.valid(old));
    state.hide();
    state.deadline = None;
    assert!(!state.valid(old));
    state.parked = true;
    assert!(!state.valid(state.generation));
}
