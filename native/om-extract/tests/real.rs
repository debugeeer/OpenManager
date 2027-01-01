use omextract::sevenz::{list, read_entry};
#[test]
fn real() {
    for f in ["/tmp/he.7z", "/tmp/h.7z"] {
        let p = std::path::Path::new(f);
        println!("{f} none {:?}", list(p, None).map(|l| l.len()));
        println!("{f} wrong {:?}", list(p, Some("x")).map(|l| l.len()));
        let l = list(p, Some("clave")).unwrap();
        println!("{l:?}");
        let mut out = Vec::new();
        read_entry(p, Some("clave"), "d/b.bin", &mut out, &|| false).unwrap();
        assert!(out == std::fs::read("/tmp/s/d/b.bin").unwrap());
        println!("{:?}", read_entry(p, Some("x"), "a.txt", &mut Vec::new(), &|| false));
    }
}
