use super::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::io::{Cursor, Write};

fn keys() -> Ed25519KeyPair {
    let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap()
}
fn sign(key: &Ed25519KeyPair, manifest: &Manifest) -> Vec<u8> {
    let payload = serde_json::to_string(manifest).unwrap();
    let signature = key.sign(payload.as_bytes());
    serde_json::to_vec(&json!({"payload":payload,"signature":hex(signature.as_ref())})).unwrap()
}
fn fixture(data: &[u8], exe: &[u8]) -> (Candidate, Manifest) {
    let version = "1.0.0-dev.900000".to_string();
    let base = stem(CHANNEL, &version);
    let candidate = Candidate {
        tag: format!("v{version}"),
        version: version.clone(),
        size: data.len() as u64,
        published: String::new(),
        notes: String::new(),
        package: format!("{base}.zip"),
        manifest: format!("{base}.json"),
    };
    let manifest = Manifest {
        product: PRODUCT.into(),
        generation: 2,
        channel: CHANNEL.into(),
        platform: PLATFORM.into(),
        version,
        package: candidate.package.clone(),
        size: candidate.size,
        sha256: hex(&Sha256::digest(data)),
        exe_size: exe.len() as u64,
        exe_sha256: hex(&Sha256::digest(exe)),
    };
    (candidate, manifest)
}
fn archive(names: &[&str]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for name in names {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"fake").unwrap();
    }
    zip.finish().unwrap().into_inner()
}
#[test]
fn 签名覆盖代次产品版本架构渠道和包内容() {
    let key = keys();
    let (c, m) = fixture(b"dummy", b"payload");
    let public = key.public_key().as_ref();
    let valid = sign(&key, &m);
    assert!(verify(&valid, &c, public).is_ok());
    assert!(verify(&valid, &c, keys().public_key().as_ref()).is_err());
    assert!(verify(b"{}", &c, public).is_err());
    let mut tampered: V = serde_json::from_slice(&valid).unwrap();
    tampered["payload"] = json!(tampered["payload"]
        .as_str()
        .unwrap()
        .replace("900000", "999999"));
    assert!(verify(&serde_json::to_vec(&tampered).unwrap(), &c, public).is_err());
    for (k, v) in [
        ("product", json!("other")),
        ("generation", json!(1)),
        ("platform", json!("windows-arm64")),
        ("channel", json!("stable")),
        ("version", json!("1.6.3")),
        ("package", json!("..\\other.zip")),
        ("size", json!(1)),
        ("exe_size", json!(u64::MAX)),
    ] {
        let mut obj = serde_json::to_value(&m).unwrap();
        obj[k] = v;
        assert!(
            verify(
                &sign(&key, &serde_json::from_value(obj).unwrap()),
                &c,
                public
            )
            .is_err(),
            "{k}"
        );
    }
}
#[test]
fn 单文件解包拒绝越界链接多文件坏包和摘要不符() {
    let dir = crate::gitops::tests::Dir::plain();
    let valid = archive(&[ENTRY]);
    let (_, manifest) = fixture(&valid, b"fake");
    for (i, data) in [
        archive(&["../version-canvas.exe"]),
        archive(&[ENTRY, "extra.dll"]),
        archive(&["other.exe"]),
        b"bad".to_vec(),
        valid[..valid.len() - 5].to_vec(),
    ]
    .into_iter()
    .enumerate()
    {
        let mut output = vec![];
        assert!(
            extract(Cursor::new(data), &manifest, &mut output, &mut || Ok(())).is_err(),
            "{i}"
        );
        assert!(output.is_empty());
    }
    let mut link = zip::ZipWriter::new(Cursor::new(vec![]));
    link.add_symlink(ENTRY, "other", zip::write::SimpleFileOptions::default())
        .unwrap();
    let mut bytes = vec![];
    assert!(extract(
        link.finish().unwrap(),
        &manifest,
        &mut bytes,
        &mut || Ok(())
    )
    .is_err());
    assert!(bytes.is_empty());
    extract(Cursor::new(&valid), &manifest, &mut bytes, &mut || Ok(())).unwrap();
    assert_eq!(bytes, b"fake");
    let path = dir.0.join("package.zip");
    fs::write(&path, &valid).unwrap();
    assert!(digest_file(&path, manifest.size, &manifest.sha256).is_ok());
    fs::write(path.clone(), vec![0; valid.len()]).unwrap();
    assert!(digest_file(&path, manifest.size, &manifest.sha256).is_err());
}
#[test]
fn 只跟随官方无凭据下载地址且空间不足不启动() {
    assert!(redirect(
        "https://release-assets.githubusercontent.com/github-production-release-asset/1/f?x=2"
    ));
    for invalid in [
        "http://release-assets.githubusercontent.com/file",
        "https://release-assets.githubusercontent.com.bad.invalid/file",
        "https://x@objects.githubusercontent.com/file",
        "https://localhost/file",
        "https://objects.githubusercontent.com:8443/file",
        "file://objects.githubusercontent.com/a",
        "https://github.com/login",
    ] {
        assert!(!redirect(invalid), "{invalid}")
    }
    assert!(space(1024, 1, 1).is_err());
    assert!(space(1024 * 1024 * 1024, 1000, 200).is_ok());
    assert!(space(u64::MAX, 1, u64::MAX).is_err());
}
#[test]
fn 主动取消或长度超限拒绝落成() {
    let file = vec![123u8; CHUNK * 3];
    let mut dst = vec![];
    let mut polls = 0;
    assert!(transfer(&file[..], &mut dst, file.len() as u64, &mut |_| {
        polls += 1;
        if polls > 1 {
            Err("取消".into())
        } else {
            Ok(())
        }
    })
    .is_err());
    assert!(dst.len() < file.len());
    assert!(transfer(&file[..], &mut vec![], 10, &mut |_| Ok(())).is_err());
    assert!(transfer(&file[..], &mut vec![], u64::MAX, &mut |_| Ok(())).is_err());
}
