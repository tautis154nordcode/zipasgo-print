pub use print_bridge_core::printing::{
    PaperInfo, PrintBackend, PrintError, PrintOptions, PrintResult, PrintScaling, PrintSubmission,
    PrintTrackingOutcome, PrinterInfo, PrinterMediaTypeInfo, PrinterTrayInfo, RawPrintOptions,
};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod cups;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(any(test, target_os = "windows"))]
mod windows_buffer;

/// Maps pixel measurements to the form's ordered size, keeping the orientation and tolerating device pixel rounding.
#[cfg(any(test, target_os = "windows"))]
pub(crate) fn windows_physical_paper_dimensions(
    form_width: f64,
    form_height: f64,
    physical_width: f64,
    physical_height: f64,
) -> Option<(f64, f64)> {
    let error = |width: f64, height: f64| {
        (width - physical_width)
            .abs()
            .max((height - physical_height).abs())
    };
    let direct = error(form_width, form_height);
    let rotated = error(form_height, form_width);
    if direct < 1.0 && direct <= rotated {
        Some((form_width, form_height))
    } else if rotated < 1.0 {
        Some((form_height, form_width))
    } else {
        None
    }
}

/// Returns the print backend of the current target platform.
pub fn default_backend() -> Box<dyn PrintBackend + Send + Sync> {
    #[cfg(target_os = "macos")]
    {
        Box::new(cups::CupsPrintBackend::macos())
    }

    #[cfg(target_os = "linux")]
    {
        Box::new(cups::CupsPrintBackend::linux())
    }

    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPrintBackend::default())
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Box::new(UnsupportedPrintBackend)
    }
}

/// Creates the Windows backend with an explicit SumatraPDF executable path.
#[cfg(target_os = "windows")]
pub fn windows_backend(
    sumatra_path: impl Into<std::path::PathBuf>,
) -> Box<dyn PrintBackend + Send + Sync> {
    Box::new(windows::WindowsPrintBackend::new(sumatra_path))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
struct UnsupportedPrintBackend;

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl PrintBackend for UnsupportedPrintBackend {
    /// Reports an unsupported platform instead of returning fake printers.
    fn list_printers(&self) -> PrintResult<Vec<PrinterInfo>> {
        Err(PrintError::UnsupportedPlatform)
    }

    /// Reports an unsupported platform instead of returning fake papers.
    fn list_papers(&self, _printer_name: &str) -> PrintResult<Vec<PaperInfo>> {
        Err(PrintError::UnsupportedPlatform)
    }

    /// Reports an unsupported platform instead of silently ignoring a print job.
    fn print_pdf(
        &self,
        _path: &std::path::Path,
        _options: &PrintOptions,
    ) -> PrintResult<PrintSubmission> {
        Err(PrintError::UnsupportedPlatform)
    }

    /// Reports an unsupported platform instead of silently ignoring a raw print job.
    fn print_raw(&self, _data: &[u8], _options: &RawPrintOptions) -> PrintResult<PrintSubmission> {
        Err(PrintError::UnsupportedPlatform)
    }
}

/// Returns the current UTC time in RFC3339, recorded as the platform submission time.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
pub(crate) fn submitted_at_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// Built-in common label sizes used when the backend cannot enumerate papers.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn common_label_papers() -> Vec<PaperInfo> {
    vec![
        PaperInfo {
            id: "label_40x30".to_string(),
            name: "40 x 30 mm".to_string(),
            width_mm: 40.0,
            height_mm: 30.0,
        },
        PaperInfo {
            id: "label_50x30".to_string(),
            name: "50 x 30 mm".to_string(),
            width_mm: 50.0,
            height_mm: 30.0,
        },
        PaperInfo {
            id: "label_60x40".to_string(),
            name: "60 x 40 mm".to_string(),
            width_mm: 60.0,
            height_mm: 40.0,
        },
        PaperInfo {
            id: "label_80x50".to_string(),
            name: "80 x 50 mm".to_string(),
            width_mm: 80.0,
            height_mm: 50.0,
        },
        PaperInfo {
            id: "label_100x150".to_string(),
            name: "100 x 150 mm".to_string(),
            width_mm: 100.0,
            height_mm: 150.0,
        },
    ]
}

/// Returns the CUPS media token; keeps an existing driver token as is.
#[cfg(any(test, target_os = "macos", target_os = "linux"))]
pub(crate) fn cups_media_option(paper: &PaperInfo) -> String {
    if is_cups_media_token(&paper.id) {
        paper.id.clone()
    } else {
        custom_media_option(paper.width_mm, paper.height_mm)
    }
}

/// Matches the Windows driver paper to the job size and builds SumatraPDF's copies, scaling, orientation and paper arguments.
#[cfg(any(test, target_os = "windows"))]
pub(crate) fn sumatra_print_settings(
    copies: u16,
    scaling: PrintScaling,
    requested: &PaperInfo,
    driver_papers: &[PaperInfo],
) -> PrintResult<String> {
    let matches = |width: f64, height: f64| {
        (width - requested.width_mm).abs() < 0.1 && (height - requested.height_mm).abs() < 0.1
    };
    let paper = driver_papers
        .iter()
        .find(|paper| matches(paper.width_mm, paper.height_mm))
        .ok_or_else(|| {
            PrintError::PaperNotFound(format!(
                "{}; configure this paper size and orientation in the Windows printer driver first",
                paper_name(requested.width_mm, requested.height_mm)
            ))
        })?;
    let paper_kind = paper
        .id
        .parse::<u16>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| PrintError::PaperNotFound(paper.name.clone()))?;
    let orientation = if requested.width_mm > requested.height_mm {
        "landscape"
    } else {
        "portrait"
    };

    let scaling = match scaling {
        PrintScaling::Fit => "fit",
        PrintScaling::Noscale => "noscale",
        PrintScaling::Shrink => "shrink",
    };

    // paperkind uses the driver number, so it doesn't depend on localised paper names and the first PDF page can't override the job's paper.
    Ok(format!(
        "{}x,{},{},paperkind={}",
        copies.max(1),
        scaling,
        orientation,
        paper_kind
    ))
}

/// Builds a custom CUPS media option from the paper size.
#[cfg(any(test, target_os = "macos", target_os = "linux"))]
pub(crate) fn custom_media_option(width_mm: f64, height_mm: f64) -> String {
    format!("Custom.{}x{}mm", format_mm(width_mm), format_mm(height_mm))
}

/// Builds a readable paper name from the size in millimetres.
pub(crate) fn paper_name(width_mm: f64, height_mm: f64) -> String {
    format!("{} x {} mm", format_mm(width_mm), format_mm(height_mm))
}

/// Formats a millimetre value without unnecessary trailing zeros.
fn format_mm(value: f64) -> String {
    if value.fract().abs() < f64::EPSILON {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

/// Finds the driver paper whose size matches the requested size.
#[cfg(any(test, target_os = "macos", target_os = "linux"))]
pub(crate) fn find_matching_paper<'a>(
    papers: &'a [PaperInfo],
    paper: &PaperInfo,
) -> Option<&'a PaperInfo> {
    papers.iter().find(|candidate| {
        (candidate.width_mm - paper.width_mm).abs() < 0.01
            && (candidate.height_mm - paper.height_mm).abs() < 0.01
    })
}

/// Uses the matching driver paper if there is one, otherwise keeps the custom request.
#[cfg(any(test, target_os = "macos", target_os = "linux"))]
pub(crate) fn resolve_paper_for_print(papers: &[PaperInfo], paper: &PaperInfo) -> PaperInfo {
    find_matching_paper(papers, paper)
        .cloned()
        .unwrap_or_else(|| paper.clone())
}

/// Detects a CUPS custom media token.
#[cfg(any(test, target_os = "macos", target_os = "linux"))]
fn is_cups_media_token(value: &str) -> bool {
    value.starts_with("Custom.")
}

#[cfg(test)]
mod tests {
    use super::{
        cups_media_option, resolve_paper_for_print, sumatra_print_settings, PaperInfo, PrintScaling,
    };

    #[test]
    fn windows_paper_uses_measured_orientation_and_nominal_dimensions() {
        assert_eq!(
            super::windows_physical_paper_dimensions(210.0, 297.0, 296.9, 209.9),
            Some((297.0, 210.0))
        );
        assert_eq!(
            super::windows_physical_paper_dimensions(230.0, 140.0, 229.9, 140.1),
            Some((230.0, 140.0))
        );
        assert_eq!(
            super::windows_physical_paper_dimensions(230.0, 140.0, 210.0, 297.0),
            None
        );
        assert_eq!(
            super::windows_physical_paper_dimensions(230.0, 230.5, 230.5, 230.0),
            Some((230.5, 230.0))
        );
    }

    #[test]
    fn sumatra_settings_select_custom_driver_paper_and_landscape() {
        let requested = windows_paper("custom_230x140mm", 230.0, 140.0);
        let driver = windows_paper("256", 230.0, 140.0);
        assert_eq!(
            sumatra_print_settings(2, PrintScaling::Fit, &requested, &[driver]).unwrap(),
            "2x,fit,landscape,paperkind=256"
        );
    }

    #[test]
    fn sumatra_settings_require_at_least_one_copy() {
        let paper = windows_paper("9", 210.0, 297.0);
        let papers = std::slice::from_ref(&paper);
        assert_eq!(
            sumatra_print_settings(0, PrintScaling::Fit, &paper, papers).unwrap(),
            "1x,fit,portrait,paperkind=9"
        );
    }

    #[test]
    fn sumatra_settings_reject_rotated_physical_paper() {
        let requested = windows_paper("custom_297x210mm", 297.0, 210.0);
        let driver = windows_paper("9", 210.0, 297.0);
        assert!(sumatra_print_settings(1, PrintScaling::Fit, &requested, &[driver]).is_err());
    }

    #[test]
    fn sumatra_settings_accept_landscape_only_when_driver_physical_page_is_landscape() {
        let requested = windows_paper("custom_297x210mm", 297.0, 210.0);
        for ((physical_width, physical_height), allowed) in
            [((210.0, 297.0), false), ((297.0, 210.0), true)]
        {
            let (width, height) = super::windows_physical_paper_dimensions(
                210.0,
                297.0,
                physical_width,
                physical_height,
            )
            .unwrap();
            let driver = windows_paper("9", width, height);
            let settings = sumatra_print_settings(1, PrintScaling::Fit, &requested, &[driver]);
            assert_eq!(settings.is_ok(), allowed);
            if allowed {
                assert_eq!(settings.unwrap(), "1x,fit,landscape,paperkind=9");
            }
        }
    }

    #[test]
    fn sumatra_settings_prefer_exact_dimensions_over_rotated_match() {
        let requested = windows_paper("custom", 230.0, 140.0);
        let rotated = windows_paper("256", 140.0, 230.0);
        let exact = windows_paper("257", 230.0, 140.0);
        assert!(
            sumatra_print_settings(1, PrintScaling::Fit, &requested, &[rotated, exact])
                .unwrap()
                .ends_with("paperkind=257")
        );
    }

    #[test]
    fn sumatra_settings_reject_missing_driver_paper_instead_of_using_pdf_size() {
        let requested = windows_paper("custom", 230.0, 140.0);
        let a4 = windows_paper("9", 210.0, 297.0);
        assert!(matches!(
            sumatra_print_settings(1, PrintScaling::Fit, &requested, &[a4]),
            Err(super::PrintError::PaperNotFound(_))
        ));
    }

    #[test]
    fn sumatra_settings_reject_synthetic_paper_ids() {
        let paper = windows_paper("label_60x40", 60.0, 40.0);
        let papers = std::slice::from_ref(&paper);
        assert!(sumatra_print_settings(1, PrintScaling::Fit, &paper, papers).is_err());
    }

    #[test]
    fn sumatra_settings_keep_portrait_for_tall_and_square_paper() {
        for (width, height) in [(140.0, 230.0), (50.0, 50.0)] {
            let paper = windows_paper("256", width, height);
            let papers = std::slice::from_ref(&paper);
            assert_eq!(
                sumatra_print_settings(1, PrintScaling::Fit, &paper, papers).unwrap(),
                "1x,fit,portrait,paperkind=256"
            );
        }
    }

    fn windows_paper(id: &str, width_mm: f64, height_mm: f64) -> PaperInfo {
        PaperInfo {
            id: id.to_string(),
            name: "2等分2".to_string(),
            width_mm,
            height_mm,
        }
    }

    #[test]
    fn cups_media_prefers_driver_token_and_ignores_label_ids() {
        let driver_paper = PaperInfo {
            id: "Custom.62x38mm".to_string(),
            name: "62 x 38 mm".to_string(),
            width_mm: 62.0,
            height_mm: 38.0,
        };
        let builtin_paper = PaperInfo {
            id: "label_60x40".to_string(),
            name: "60 x 40 mm".to_string(),
            width_mm: 60.0,
            height_mm: 40.0,
        };

        assert_eq!(cups_media_option(&driver_paper), "Custom.62x38mm");
        assert_eq!(cups_media_option(&builtin_paper), "Custom.60x40mm");
    }

    #[test]
    fn resolve_paper_for_print_uses_custom_size_when_driver_has_no_match() {
        let driver_paper = PaperInfo {
            id: "Custom.62x38mm".to_string(),
            name: "62 x 38 mm".to_string(),
            width_mm: 62.0,
            height_mm: 38.0,
        };
        let requested = PaperInfo {
            id: "custom_37x19mm".to_string(),
            name: "37 x 19 mm".to_string(),
            width_mm: 37.0,
            height_mm: 19.0,
        };

        let resolved = resolve_paper_for_print(&[driver_paper], &requested);

        assert_eq!(resolved, requested);
        assert_eq!(cups_media_option(&resolved), "Custom.37x19mm");
    }
}
