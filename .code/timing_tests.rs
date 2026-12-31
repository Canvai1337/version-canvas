use super::*;
#[test]
fn 按呈现时刻还原重排帧且不拿平均帧率代替样本时间() {
    let (times, rate) = present(vec![40, 0, 120, 80], 1000, 0.16).unwrap();
    assert_eq!(rate, Some(25.));
    assert_eq!(times, [0., 0.04, 0.08, 0.12]);
    let (times, rate) = present(vec![0, 5, 2, 6], 30, 0.25).unwrap();
    assert_eq!(rate, None);
    assert_eq!(times[1], 2. / 30.);
    let item = Timing {
        duration: 0.25,
        has_audio: false,
        frame_count: 4,
        vfr: true,
        fps: rate,
        width: 16,
        height: 16,
        frame_times: times,
    };
    assert_eq!(item.frame(0.1), Some(1));
    assert_eq!(item.frame(0.25), None);
    assert_eq!(item.frame(f64::NAN), None);
}
#[test]
fn 拒绝无法证明的时间轴和损坏容器() {
    assert!(present(vec![0, 0, 1], 30, 1.).is_none());
    assert!(present(vec![-1, 0, 1], 30, 1.).is_none());
    assert!(present(vec![0, 31], 30, 1.).is_none());
    assert!(present(vec![0, 1], 0, 1.).is_none());
    assert!(present(vec![0; MAX_FRAMES + 1], 30, 3.).is_none());
    assert!(parse(b"not a movie").is_none());
    assert!(parse(b"\x00\x00\x00\x40ftypisom").is_none())
}
