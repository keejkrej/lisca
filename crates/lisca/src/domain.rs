//! Rust-owned persisted kernel and CLI types for LiSCA workspaces.
//!
//! This module is the current explicit Rust source for the on-disk types the
//! align, crop, annotate, and analysis kernels read and write. It is not
//! generated from the Effect contracts, OpenAPI, or typify, and no contract
//! generator owns these definitions. The JSON field names and serde attributes
//! carried by [`definitions`] define the persisted workspace format; changing
//! one is an on-disk migration.
//!
//! Wire-only request, profile, memory, task, and HTTP types from the retired
//! Axum server are intentionally absent.

mod definitions;

pub use definitions::*;

/// An acquisition source read by the align and image-source kernels.
pub type ImageSource = AlignerSource;

impl AssayIntervalUnit {
    pub const fn as_str(self) -> &'static str {
        match self {
            AssayIntervalUnit::Second => "second",
            AssayIntervalUnit::Minute => "minute",
            AssayIntervalUnit::Hour => "hour",
        }
    }
}

#[cfg(test)]
mod tests {
    //! Locks the persisted JSON shape of the kernel types. If a field name or
    //! serde representation changes here, workspaces already on disk may stop
    //! loading; update it with a migration, not a wire-contract change.
    use super::*;
    use serde_json::json;

    #[test]
    fn aligner_source_is_internally_tagged() {
        let source = AlignerSource::Folder {
            path: "/data".into(),
            subfolder_template: "Pos{p}".into(),
            filename_template: "img_{t}".into(),
        };
        let value = serde_json::to_value(&source).unwrap();
        assert_eq!(value["kind"], "folder");
        assert_eq!(value["subfolderTemplate"], "Pos{p}");
        let back: AlignerSource = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), value);
    }

    #[test]
    fn frame_payload_uses_camel_case_and_pixel_type_enum() {
        let value = json!({
            "width": 4,
            "height": 4,
            "dataBase64": "AA==",
            "pixelType": "uint8",
            "contrastDomain": { "min": 0, "max": 255 },
            "suggestedContrast": { "min": 0, "max": 255 },
            "appliedContrast": { "min": 0, "max": 255 },
        });
        let payload: FramePayload = serde_json::from_value(value).unwrap();
        assert_eq!(payload.pixel_type, PixelType::Uint8);
        let reser = serde_json::to_value(&payload).unwrap();
        assert_eq!(reser["pixelType"], "uint8");
    }

    #[test]
    fn roi_index_entry_omits_shape() {
        let entry: RoiIndexEntry = serde_json::from_value(json!({
            "roi": 0,
            "fileName": "roi0.tif",
            "bbox": { "roi": 0, "x": 1, "y": 2, "w": 3, "h": 4 },
        }))
        .unwrap();
        assert_eq!(entry.roi, 0);
        assert_eq!(entry.bbox.w, 3);
        assert_eq!(entry.bbox.h, 4);
    }

    #[test]
    fn detect_grid_request_omits_optional_overrides() {
        let value = json!({
            "source": { "kind": "nd2", "path": "/data/experiment.nd2" },
            "request": { "pos": 1, "channel": 0, "time": 0, "z": 0 },
            "shape": "hex"
        });
        let request: DetectGridRequest = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(request.request.pos, 1);
        assert_eq!(request.shape, Some(AlignGridShape::Hex));
        assert!(request.pattern_width.is_none());
        let serialized = serde_json::to_value(&request).unwrap();
        assert_eq!(serialized["shape"], "hex");
        assert!(serialized.get("patternWidth").is_none());
    }

    #[test]
    fn assay_json_preserves_on_disk_field_names() {
        let value = json!({
            "type": "transfection",
            "name": "run",
            "interval": { "value": 15, "unit": "minute" },
            "workspace": { "path": "/data" },
            "data": {
                "type": "folder",
                "path": "/data",
                "template": { "filename": "img_{t}", "subfolder": "Pos{p}" },
            },
            "samples": [],
        });
        let assay: AssayJsonFile = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(assay.interval.unit.as_str(), "minute");
        let serialized = serde_json::to_value(&assay).unwrap();
        assert_eq!(serialized["type"], "transfection");
        assert_eq!(serialized["interval"]["unit"], "minute");
        assert_eq!(serialized["data"]["type"], "folder");
        assert_eq!(serialized["data"]["template"]["subfolder"], "Pos{p}");
    }
}
