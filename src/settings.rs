use std::{env, fs, io, path::PathBuf};

#[derive(Clone, Copy)]
pub(crate) struct LayoutSettings {
    pub(crate) reference_width: f32,
    pub(crate) inspector_width: f32,
    pub(crate) show_references: bool,
    pub(crate) show_details: bool,
}

impl Default for LayoutSettings {
    fn default() -> Self {
        Self {
            reference_width: 215.,
            inspector_width: 310.,
            show_references: true,
            show_details: true,
        }
    }
}

impl LayoutSettings {
    pub(crate) fn load() -> Option<Self> {
        let metadata = fs::metadata(layout_file()?).ok()?;
        if metadata.len() > 512 {
            return None;
        }
        let input = fs::read_to_string(layout_file()?).ok()?;
        parse(&input)
    }

    pub(crate) fn save(self) -> io::Result<()> {
        let Some(path) = layout_file() else {
            return Ok(());
        };
        let Some(folder) = path.parent() else {
            return Ok(());
        };
        fs::create_dir_all(folder)?;
        let pending = folder.join(format!("layout-{}.tmp", std::process::id()));
        let input = format!(
            "1\n{}\n{}\n{}\n{}\n",
            self.reference_width, self.inspector_width, self.show_references, self.show_details,
        );
        fs::write(&pending, input)?;
        if let Err(error) = fs::rename(&pending, path) {
            let _ = fs::remove_file(pending);
            return Err(error);
        }
        Ok(())
    }
}

fn parse(input: &str) -> Option<LayoutSettings> {
    let mut lines = input.lines();
    if lines.next()? != "1" {
        return None;
    }
    let reference_width = lines.next()?.parse::<f32>().ok()?;
    let inspector_width = lines.next()?.parse::<f32>().ok()?;
    if !reference_width.is_finite() || !inspector_width.is_finite() {
        return None;
    }
    Some(LayoutSettings {
        reference_width: reference_width.clamp(172., 310.),
        inspector_width: inspector_width.clamp(250., 420.),
        show_references: lines.next()?.parse().ok()?,
        show_details: lines.next()?.parse().ok()?,
    })
}

fn layout_file() -> Option<PathBuf> {
    let directory = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    directory
        .is_absolute()
        .then(|| directory.join("GitVee").join("layout-v1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_saved_widths_and_ignores_invalid_versions_or_non_finite_values() {
        let settings = parse("1\n999\n12\nfalse\ntrue\n").unwrap();
        assert_eq!(
            (settings.reference_width, settings.inspector_width),
            (310., 250.)
        );
        assert!(!settings.show_references);
        assert!(settings.show_details);
        assert!(parse("2\n215\n310\ntrue\ntrue\n").is_none());
        assert!(parse("1\nNaN\n310\ntrue\ntrue\n").is_none());
    }
}
