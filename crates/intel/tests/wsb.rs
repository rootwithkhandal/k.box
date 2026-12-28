use std::path::Path;

use kbox_intel::wsb::{WsbConfig, WsbError, render_wsb, stage_attachment};

#[test]
fn default_wsb_is_offline_readonly_and_escaped() {
    let folder = Path::new(r"C:\Temp\a&b<c>");
    let xml = render_wsb(folder, &WsbConfig::default()).unwrap();
    assert!(xml.contains("<Networking>Disable</Networking>"));
    assert!(xml.contains("<ReadOnly>true</ReadOnly>"));
    assert!(xml.contains("<ClipboardRedirection>Disable</ClipboardRedirection>"));
    assert!(xml.contains("<ProtectedClient>Enable</ProtectedClient>"));
    assert!(xml.contains("<VGpu>Disable</VGpu>"));
    assert!(xml.contains("<AudioInput>Disable</AudioInput>"));
    assert!(xml.contains("<VideoInput>Disable</VideoInput>"));
    assert!(xml.contains("<PrinterRedirection>Disable</PrinterRedirection>"));
    assert!(xml.contains(r"<HostFolder>C:\Temp\a&amp;b&lt;c&gt;</HostFolder>"));
}

#[test]
fn refuses_relative_profile_and_root_folders() {
    let cfg = WsbConfig::default();
    assert!(matches!(render_wsb(Path::new("rel/dir"), &cfg), Err(WsbError::InvalidHostFolder)));
    assert!(matches!(render_wsb(Path::new(r"C:\"), &cfg), Err(WsbError::ForbiddenHostFolder)));
    assert!(matches!(
        render_wsb(Path::new(r"C:\Users\alice\.kbox\mail"), &cfg),
        Err(WsbError::ForbiddenHostFolder)
    ));
    assert!(matches!(
        render_wsb(Path::new(r"C:\Users\alice\.ssh"), &cfg),
        Err(WsbError::ForbiddenHostFolder)
    ));
}

#[test]
fn stages_attachment_isolated_from_wsb_file() {
    let tmp = tempfile::tempdir().unwrap();
    let (wsb_path, mapped_dir) =
        stage_attachment(tmp.path(), "../../CON", b"untrusted", &WsbConfig::default()).unwrap();
    assert!(wsb_path.is_file());
    assert!(mapped_dir.is_dir());
    // The .wsb file must live outside the mapped folder.
    assert!(!wsb_path.starts_with(&mapped_dir));
    // Filename is sanitized safely.
    assert_eq!(
        std::fs::read(mapped_dir.join("email-note")).unwrap(),
        b"untrusted"
    );
    let xml = std::fs::read_to_string(&wsb_path).unwrap();
    assert!(xml.contains("<ReadOnly>true</ReadOnly>"));
}
