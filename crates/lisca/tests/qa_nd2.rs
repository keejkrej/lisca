//! Exercise the real ND2 adapter and crop publisher on a bounded selection.
//! Invoked only by scripts/qa/nd2.py against its disposable workspace.

use std::{env, path::Path};

use lisca::{
    aligner::{crop_roi_position, scan_source},
    domain::{AlignerSource, CropRoiRequest},
};

#[test]
#[ignore = "requires the private ND2 acquisition and QA workspace"]
fn native_nd2_crop() {
    let workspace_path = env::var("LISCA_QA_ND2_WORK").expect("temporary workspace");
    let source = AlignerSource::Nd2 {
        path: env::var("LISCA_QA_ND2").expect("read-only ND2"),
    };
    assert!(!Path::new(&workspace_path).join("roi").exists());
    let mut scan = scan_source(source.clone()).expect("ND2 metadata");
    assert_eq!(scan.positions, (0..84).collect::<Vec<_>>());
    assert_eq!(scan.position_labels[1], "2");
    assert_eq!(scan.channels, [0, 1, 2]);
    assert_eq!(scan.times, (0..=180).collect::<Vec<_>>());
    assert_eq!(scan.z_slices, [0]);

    // The operator selects one field. Restrict its scan to limit network reads
    // while preserving acquisition time IDs for downstream analysis.
    scan.times.retain(|t| t % 15 == 0);
    scan.channels.truncate(2);
    let request = CropRoiRequest {
        output_format: None,
        overwrite: false,
        positions: vec![1],
        request_id: "nd2-qa".to_owned(),
        source,
        workspace_path,
    };
    let output = crop_roi_position(&request, &scan, 1, || false).expect("ND2 crop");
    assert!(!output.skipped);
    assert_eq!(output.roi_pages, 144 * 13 * 2);
}
