//! 每项只使用进程内自己创建、随机命名的管道和合成字节，不读取任何实例的端点。
use super::*;
use std::sync::mpsc;
use std::time::Instant;

fn pair() -> (File, File) {
    let id = uuid::Uuid::new_v4().to_string();
    let server = create_pipe(&id).unwrap();
    let client = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(name(&id))
        .unwrap();
    (server, client)
}

#[test]
fn 未读完不入账_回执未取不重做_同一监听线程继续服务() {
    let id = uuid::Uuid::new_v4().to_string();
    let mut server = create_pipe(&id).unwrap();
    let open = || OpenOptions::new().read(true).write(true)
        .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(name(&id)).unwrap();
    let (tx, rx) = mpsc::channel();
    listen(move |timer| {
        let mut count = 0;
        for _ in 0..3 {
            exchange(&mut server, &timer, |q| {
                if q["add"] == true {
                    count += 1;
                }
                Ok(json!({"count":count}))
            });
            tx.send(count).unwrap();
        }
    }).unwrap();
    let wait = || rx.recv_timeout(Duration::from_secs(4)).unwrap();
    let mut partial = open();
    partial.write_all(&[50, 0, 0, 0, b'{']).unwrap();
    assert_eq!(wait(), 0);
    let mut abandoned = open();
    send(&mut abandoned, br#"{"add":true}"#).unwrap();
    assert_eq!(wait(), 1);
    let mut next = open();
    send(&mut next, b"{}").unwrap();
    assert_eq!(receive(&mut next, MAX).unwrap(), br#"{"count":1}"#);
    assert_eq!(wait(), 1);
}

#[test]
fn 分半的请求与未接收的回执能自行结束等待() {
    for mode in ["header", "body", "reply", "flush"] {
        let (mut server, mut client) = pair();
        match mode {
            "header" => client.write_all(&[8, 0]).unwrap(),
            "body" => client.write_all(&[8, 0, 0, 0, 1]).unwrap(),
            _ => {}
        }
        let (tx, rx) = mpsc::channel();
        listen(move |timer| {
            let start = Instant::now();
            let failed = match mode {
                "header" | "body" => timer.request(&mut server).is_err(),
                "reply" => timer.reply(&mut server, &vec![7; 512 * 1024]).is_err(),
                _ => timer.reply(&mut server, b"OK").is_err(),
            };
            tx.send((start.elapsed(), failed)).unwrap();
        }).unwrap();
        // 超时也先让模拟对端正常关闭，回收测试线程再断言。
        let result = rx.recv_timeout(Duration::from_millis(2600));
        drop(client);
        if result.is_err() {
            rx.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        let (elapsed, failed) = result.unwrap_or_else(|_| panic!("{mode} 仍在等待客户端"));
        assert!(failed, "{mode} 未报告通信中断");
        assert!(elapsed >= Duration::from_millis(500));
    }
}

#[test]
fn 处理期间不受读超时影响_随后正常发送多段回执() {
    let (mut server, mut client) = pair();
    let (tx, rx) = mpsc::channel();
    listen(move |timer| {
        let request = timer.request(&mut server).unwrap();
        assert_eq!(request, vec![9; MAX]);
        std::thread::sleep(Duration::from_millis(1800));
        timer.reply(&mut server, &vec![5; 2 * 1024 * 1024]).unwrap();
        tx.send(()).unwrap();
    }).unwrap();
    send(&mut client, &vec![9; MAX]).unwrap();
    assert_eq!(receive(&mut client, 3 * 1024 * 1024).unwrap(), vec![5; 2 * 1024 * 1024]);
    rx.recv_timeout(Duration::from_secs(4)).unwrap();
}
