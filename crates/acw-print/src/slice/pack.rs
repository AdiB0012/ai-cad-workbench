//! The sliced plate as Bambu Connect takes it (F-807): a 3MF with the
//! G-code in it, which only Bambu Studio and OrcaSlicer write.
//!
//! The slicer's file goes on as it is, but for one value. The command line
//! of both leaves out what Bambu Lab calls the printer's model, `C12` for
//! the P1S: it looks for that in a folder that no release has
//! (bambulab/BambuStudio, issue 12870). Bambu Connect goes by it to offer
//! the printers the job is for, so the app fills it in from the slicer's own
//! file about the printer.

use std::io::{Read, Seek, Write};

use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// The G-code in the 3MF, and what the slicer says of the plate.
const GCODE: &str = "Metadata/plate_1.gcode";
const ABOUT: &str = "Metadata/slice_info.config";

/// The most the slicer may say of a plate. It is a page of text.
const MAX_ABOUT: u64 = 4 * 1024 * 1024;

/// Remarks of the slicers about the film the printer's camera makes, which
/// change nothing on the part.
const OF_THE_FILM: &str = "timelapse";

/// Copies the slicer's `file` to `to` with the printer's `model` in it, and
/// answers what the slicer warns of, by the names it gives its warnings.
pub(super) fn pack(
    file: impl Read + Seek,
    to: impl Write + Seek,
    model: Option<&str>,
) -> Result<Vec<String>, String> {
    let broken =
        |err: zip::result::ZipError| format!("its file with the plate does not read: {err}");
    let mut from = ZipArchive::new(file).map_err(broken)?;
    if from.index_for_name(GCODE).is_none() {
        return Err("its file with the plate holds no G-code".into());
    }
    let mut about = String::new();
    from.by_name(ABOUT)
        .map_err(broken)?
        .take(MAX_ABOUT)
        .read_to_string(&mut about)
        .map_err(|err| broken(err.into()))?;
    let said = from.index_for_name(ABOUT);
    let mut out = ZipWriter::new(to);
    for at in 0..from.len() {
        let entry = from.by_index_raw(at).map_err(broken)?;
        if Some(at) == said {
            out.start_file(ABOUT, SimpleFileOptions::default())
                .and_then(|()| Ok(out.write_all(named(&about, model).as_bytes())?))
        } else {
            out.raw_copy_file(entry)
        }
        .map_err(broken)?;
    }
    out.finish()
        .and_then(|mut done| Ok(done.flush()?))
        .map_err(broken)?;
    Ok(warnings(&about))
}

/// What the slicer says of the plate, with the printer's `model` where it
/// left that out. The model comes from a file of the slicer's, so only
/// letters and digits go in.
fn named(about: &str, model: Option<&str>) -> String {
    const EMPTY: &str = "key=\"printer_model_id\" value=\"\"";
    match model.filter(|id| id.bytes().all(|b| b.is_ascii_alphanumeric())) {
        Some(id) => about.replacen(
            EMPTY,
            &format!("key=\"printer_model_id\" value=\"{id}\""),
            1,
        ),
        None => about.to_string(),
    }
}

/// The names of the slicer's warnings, each once.
fn warnings(about: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for warning in about.split("<warning ").skip(1) {
        let name = warning
            .split('>')
            .next()
            .and_then(|tag| tag.split_once("msg=\""))
            .and_then(|(_, rest)| rest.split('"').next())
            .unwrap_or_default();
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        if !name.is_empty()
            && name.len() <= 100
            && name.bytes().all(plain)
            && !name.contains(OF_THE_FILM)
            && !names.iter().any(|known| known == name)
        {
            names.push(name.to_string());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// What OrcaSlicer 2.5.4 writes, cut short.
    const PLATE: &str = r#"<config>
  <plate>
    <metadata key="index" value="1"/>
    <metadata key="printer_model_id" value=""/>
    <metadata key="nozzle_diameters" value="0.4"/>
    <warning msg="bed_temperature_too_high_than_filament" level="3" error_code ="1000C001"  />
    <warning msg="not_support_traditional_timelapse" level="1" error_code ="10014001"  />
    <warning msg="bed_temperature_too_high_than_filament" level="3" error_code ="1000C001"  />
    <warning msg="odd &quot; words" level="3"/>
  </plate>
</config>"#;

    fn written(entries: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    }

    fn entry(file: &Cursor<Vec<u8>>, name: &str) -> String {
        let mut text = String::new();
        ZipArchive::new(file.clone())
            .unwrap()
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    fn packed(about: &str, model: Option<&str>) -> (Cursor<Vec<u8>>, Vec<String>) {
        let file = written(&[(GCODE, "G1 X1"), (ABOUT, about), ("3D/m.model", "<model/>")]);
        let mut to = Cursor::new(Vec::new());
        let warnings = pack(file, &mut to, model).unwrap();
        (to, warnings)
    }

    #[test]
    fn the_printers_model_is_filled_in_and_the_rest_stays() {
        let (file, warnings) = packed(PLATE, Some("C12"));
        let about = entry(&file, ABOUT);
        assert_eq!(
            about,
            PLATE.replace(
                r#""printer_model_id" value="""#,
                r#""printer_model_id" value="C12""#
            )
        );
        assert_eq!(entry(&file, GCODE), "G1 X1");
        assert_eq!(entry(&file, "3D/m.model"), "<model/>");
        assert_eq!(warnings, ["bed_temperature_too_high_than_filament"]);
    }

    #[test]
    fn a_model_the_slicer_wrote_or_nobody_knows_stays_as_it_is() {
        let own = PLATE.replace(
            r#""printer_model_id" value="""#,
            r#""printer_model_id" value="C11""#,
        );
        assert_eq!(entry(&packed(&own, Some("C12")).0, ABOUT), own);
        assert_eq!(entry(&packed(PLATE, None).0, ABOUT), PLATE);
        // A damaged file of the slicer's about its printer.
        assert_eq!(entry(&packed(PLATE, Some("\"/><x")).0, ABOUT), PLATE);
    }

    #[test]
    fn a_file_without_a_plate_is_refused() {
        let refused =
            |file: Cursor<Vec<u8>>| pack(file, Cursor::new(Vec::new()), Some("C12")).unwrap_err();
        assert!(refused(Cursor::new(b"no zip".to_vec())).contains("does not read"));
        assert!(refused(written(&[(GCODE, "G1")])).contains("does not read"));
        assert!(refused(written(&[(ABOUT, PLATE)])).contains("no G-code"));
    }
}
