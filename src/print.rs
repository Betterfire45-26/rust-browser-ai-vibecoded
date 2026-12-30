//! Bounded in-memory Phase 1 print settings, page-range parsing, and print-job lifecycle.
//!
//! No OS print-spooler integration, PDF rasterization, or print-preview UI is wired here.

use std::fmt;

pub const DEFAULT_MAX_PRINT_JOBS: usize = 64;
pub const DEFAULT_MAX_PAGES_PER_JOB: u32 = 10_000;
pub const MIN_SCALE_PERCENT: u16 = 10;
pub const MAX_SCALE_PERCENT: u16 = 200;
pub const DEFAULT_SCALE_PERCENT: u16 = 100;
pub const MAX_COPIES: u16 = 999;
pub const MIN_CUSTOM_PAPER_MM: u16 = 10;
pub const MAX_CUSTOM_PAPER_MM: u16 = 2_000;
pub const MAX_RANGE_INPUT_BYTES: usize = 256;
pub const MAX_RANGE_SEGMENTS: usize = 64;
pub const MAX_TITLE_BYTES: usize = 256;
pub const MAX_PRINTER_NAME_BYTES: usize = 128;
pub const MAX_PDF_FILENAME_BYTES: usize = 128;
pub const MAX_ERROR_BYTES: usize = 256;

/// Supported paper sizes with optional bounded custom dimensions in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperSize {
    #[default]
    Letter,
    Legal,
    A4,
    A3,
    A5,
    Custom {
        width_mm: u16,
        height_mm: u16,
    },
}

impl PaperSize {
    /// Creates a validated custom paper size in millimeters.
    pub fn custom(width_mm: u16, height_mm: u16) -> Result<Self, PrintError> {
        if !(MIN_CUSTOM_PAPER_MM..=MAX_CUSTOM_PAPER_MM).contains(&width_mm)
            || !(MIN_CUSTOM_PAPER_MM..=MAX_CUSTOM_PAPER_MM).contains(&height_mm)
        {
            return Err(PrintError::InvalidPaperSize {
                width_mm,
                height_mm,
            });
        }
        Ok(Self::Custom {
            width_mm,
            height_mm,
        })
    }

    /// Returns portrait `(width_mm, height_mm)` dimensions in millimeters.
    pub fn dimensions_mm(self) -> (u16, u16) {
        match self {
            Self::Letter => (216, 279),
            Self::Legal => (216, 356),
            Self::A4 => (210, 297),
            Self::A3 => (297, 420),
            Self::A5 => (148, 210),
            Self::Custom {
                width_mm,
                height_mm,
            } => (width_mm, height_mm),
        }
    }

    /// Returns `(width_mm, height_mm)` adjusted for the given orientation.
    pub fn oriented_dimensions_mm(self, orientation: PageOrientation) -> (u16, u16) {
        let (width_mm, height_mm) = self.dimensions_mm();
        match orientation {
            PageOrientation::Portrait => (width_mm, height_mm),
            PageOrientation::Landscape => (height_mm, width_mm),
        }
    }
}

/// Page orientation for printed output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageOrientation {
    #[default]
    Portrait,
    Landscape,
}

/// Color output mode for print jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintColorMode {
    #[default]
    Color,
    Grayscale,
}

/// Duplexing behavior for multi-page print jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplexMode {
    #[default]
    Simplex,
    LongEdge,
    ShortEdge,
}

/// Page margin preset or custom margins in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintMargins {
    #[default]
    Default,
    None,
    Minimum,
    Custom {
        top_mm: u16,
        right_mm: u16,
        bottom_mm: u16,
        left_mm: u16,
    },
}

impl PrintMargins {
    /// Returns `(top_mm, right_mm, bottom_mm, left_mm)` in millimeters.
    pub fn as_mm(self) -> (u16, u16, u16, u16) {
        match self {
            Self::Default => (10, 10, 10, 10),
            Self::None => (0, 0, 0, 0),
            Self::Minimum => (4, 4, 4, 4),
            Self::Custom {
                top_mm,
                right_mm,
                bottom_mm,
                left_mm,
            } => (top_mm, right_mm, bottom_mm, left_mm),
        }
    }

    /// Validates that margins leave a positive printable area on the oriented sheet.
    pub fn validate_for_paper(
        self,
        paper_size: PaperSize,
        orientation: PageOrientation,
    ) -> Result<(), PrintError> {
        let (width_mm, height_mm) = paper_size.oriented_dimensions_mm(orientation);
        let (top_mm, right_mm, bottom_mm, left_mm) = self.as_mm();
        let horizontal = left_mm.saturating_add(right_mm);
        let vertical = top_mm.saturating_add(bottom_mm);
        if horizontal >= width_mm || vertical >= height_mm {
            return Err(PrintError::InvalidMargins);
        }
        Ok(())
    }
}

/// Scaling setting for printed pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintScale {
    FitToPage,
    Percent(u16),
}

impl Default for PrintScale {
    fn default() -> Self {
        Self::Percent(DEFAULT_SCALE_PERCENT)
    }
}

impl PrintScale {
    /// Creates a bounded percentage scale within [`MIN_SCALE_PERCENT`]..=[`MAX_SCALE_PERCENT`].
    pub fn percent(percent: u16) -> Result<Self, PrintError> {
        if !(MIN_SCALE_PERCENT..=MAX_SCALE_PERCENT).contains(&percent) {
            return Err(PrintError::InvalidScale {
                percent,
                min: MIN_SCALE_PERCENT,
                max: MAX_SCALE_PERCENT,
            });
        }
        Ok(Self::Percent(percent))
    }

    /// Validates the scale configuration.
    pub fn validate(self) -> Result<(), PrintError> {
        if let Self::Percent(percent) = self {
            Self::percent(percent)?;
        }
        Ok(())
    }
}

/// Inclusive 1-based page range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRange {
    pub start: u32,
    pub end: u32,
}

impl PageRange {
    /// Creates an inclusive 1-based page range where `1 <= start <= end`.
    pub fn new(start: u32, end: u32) -> Result<Self, PrintError> {
        if start == 0 || end == 0 || start > end {
            return Err(PrintError::InvalidPageRange);
        }
        Ok(Self { start, end })
    }

    /// Returns the number of pages covered by this range.
    pub fn page_count(self) -> u32 {
        self.end - self.start + 1
    }

    /// Returns `true` when `page` falls within this inclusive range.
    pub fn contains(self, page: u32) -> bool {
        (self.start..=self.end).contains(&page)
    }
}

/// Page selection for a print job.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PageRangeSelection {
    #[default]
    All,
    Ranges(Vec<PageRange>),
}

impl PageRangeSelection {
    /// Validates the page selection against `total_pages`.
    pub fn validate(&self, total_pages: u32) -> Result<(), PrintError> {
        if total_pages == 0 {
            return Err(PrintError::ZeroTotalPages);
        }
        match self {
            Self::All => Ok(()),
            Self::Ranges(ranges) => {
                if ranges.is_empty() {
                    return Err(PrintError::EmptyPageRange);
                }
                if ranges.len() > MAX_RANGE_SEGMENTS {
                    return Err(PrintError::TooManyPageRangeSegments {
                        count: ranges.len(),
                        max: MAX_RANGE_SEGMENTS,
                    });
                }
                for range in ranges {
                    if range.start == 0 || range.end == 0 || range.start > range.end {
                        return Err(PrintError::InvalidPageRange);
                    }
                    if range.start > total_pages {
                        return Err(PrintError::PageOutOfBounds {
                            page: range.start,
                            total_pages,
                        });
                    }
                    if range.end > total_pages {
                        return Err(PrintError::PageOutOfBounds {
                            page: range.end,
                            total_pages,
                        });
                    }
                }
                Ok(())
            }
        }
    }

    /// Returns `true` when the 1-based `page` is included in the selection.
    pub fn contains_page(&self, page: u32) -> bool {
        if page == 0 {
            return false;
        }
        match self {
            Self::All => true,
            Self::Ranges(ranges) => ranges.iter().any(|range| range.contains(page)),
        }
    }

    /// Counts distinct selected pages within `1..=total_pages`.
    pub fn selected_page_count(&self, total_pages: u32) -> u32 {
        if total_pages == 0 {
            return 0;
        }
        match self {
            Self::All => total_pages,
            Self::Ranges(ranges) => {
                let mut normalized: Vec<PageRange> = ranges
                    .iter()
                    .filter(|range| {
                        range.start != 0 && range.start <= range.end && range.start <= total_pages
                    })
                    .map(|range| PageRange {
                        start: range.start,
                        end: range.end.min(total_pages),
                    })
                    .collect();
                if normalized.is_empty() {
                    return 0;
                }
                normalized.sort_by_key(|range| (range.start, range.end));
                let mut total = 0_u32;
                let mut current = normalized[0];
                for next in normalized.into_iter().skip(1) {
                    if current.end.saturating_add(1) >= next.start {
                        current.end = current.end.max(next.end);
                    } else {
                        total = total.saturating_add(current.page_count());
                        current = next;
                    }
                }
                total.saturating_add(current.page_count())
            }
        }
    }
}

/// Parses and normalizes a comma-separated 1-based page range list (for example `"1-3, 5"`).
pub fn parse_page_ranges(input: &str, total_pages: u32) -> Result<PageRangeSelection, PrintError> {
    if total_pages == 0 {
        return Err(PrintError::ZeroTotalPages);
    }
    if input.len() > MAX_RANGE_INPUT_BYTES {
        return Err(PrintError::PageRangeInputTooLong {
            len: input.len(),
            max: MAX_RANGE_INPUT_BYTES,
        });
    }
    if input.chars().any(char::is_control) {
        return Err(PrintError::InvalidPageRange);
    }

    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(PrintError::EmptyPageRange);
    }

    let mut parsed = Vec::new();
    for raw_segment in trimmed.split(',') {
        if parsed.len() >= MAX_RANGE_SEGMENTS {
            return Err(PrintError::TooManyPageRangeSegments {
                count: parsed.len() + 1,
                max: MAX_RANGE_SEGMENTS,
            });
        }

        let segment = raw_segment.trim();
        if segment.is_empty() {
            return Err(PrintError::InvalidPageRange);
        }

        let range = if let Some((start_raw, end_raw)) = segment.split_once('-') {
            let start = parse_page_number(start_raw.trim())?;
            let end = parse_page_number(end_raw.trim())?;
            if start > end {
                return Err(PrintError::InvalidPageRange);
            }
            if start > total_pages {
                return Err(PrintError::PageOutOfBounds {
                    page: start,
                    total_pages,
                });
            }
            if end > total_pages {
                return Err(PrintError::PageOutOfBounds {
                    page: end,
                    total_pages,
                });
            }
            PageRange { start, end }
        } else {
            let page = parse_page_number(segment)?;
            if page > total_pages {
                return Err(PrintError::PageOutOfBounds { page, total_pages });
            }
            PageRange {
                start: page,
                end: page,
            }
        };
        parsed.push(range);
    }

    parsed.sort_by_key(|range| (range.start, range.end));
    let mut merged: Vec<PageRange> = Vec::with_capacity(parsed.len());
    for range in parsed {
        if let Some(last) = merged.last_mut() {
            if last.end.saturating_add(1) >= range.start {
                last.end = last.end.max(range.end);
                continue;
            }
        }
        merged.push(range);
    }

    Ok(PageRangeSelection::Ranges(merged))
}

fn parse_page_number(segment: &str) -> Result<u32, PrintError> {
    if segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(PrintError::InvalidPageRange);
    }
    let page: u32 = segment.parse().map_err(|_| PrintError::InvalidPageRange)?;
    if page == 0 {
        return Err(PrintError::InvalidPageRange);
    }
    Ok(page)
}

/// Complete configuration for a print job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintSettings {
    pub copies: u16,
    pub paper_size: PaperSize,
    pub orientation: PageOrientation,
    pub margins: PrintMargins,
    pub scale: PrintScale,
    pub color_mode: PrintColorMode,
    pub duplex: DuplexMode,
    pub page_ranges: PageRangeSelection,
    pub print_headers_and_footers: bool,
    pub print_backgrounds: bool,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            copies: 1,
            paper_size: PaperSize::default(),
            orientation: PageOrientation::default(),
            margins: PrintMargins::default(),
            scale: PrintScale::default(),
            color_mode: PrintColorMode::default(),
            duplex: DuplexMode::default(),
            page_ranges: PageRangeSelection::default(),
            print_headers_and_footers: true,
            print_backgrounds: false,
        }
    }
}

impl PrintSettings {
    /// Validates settings independent of document page count.
    pub fn validate_basics(&self) -> Result<(), PrintError> {
        if !(1..=MAX_COPIES).contains(&self.copies) {
            return Err(PrintError::InvalidCopies {
                copies: self.copies,
                max: MAX_COPIES,
            });
        }
        if let PaperSize::Custom {
            width_mm,
            height_mm,
        } = self.paper_size
        {
            PaperSize::custom(width_mm, height_mm)?;
        }
        self.margins
            .validate_for_paper(self.paper_size, self.orientation)?;
        self.scale.validate()?;
        if let PageRangeSelection::Ranges(ranges) = &self.page_ranges {
            if ranges.is_empty() {
                return Err(PrintError::EmptyPageRange);
            }
            if ranges.len() > MAX_RANGE_SEGMENTS {
                return Err(PrintError::TooManyPageRangeSegments {
                    count: ranges.len(),
                    max: MAX_RANGE_SEGMENTS,
                });
            }
            for range in ranges {
                PageRange::new(range.start, range.end)?;
            }
        }
        Ok(())
    }

    /// Validates settings against a known document page count.
    pub fn validate_for_total_pages(&self, total_pages: u32) -> Result<(), PrintError> {
        self.validate_basics()?;
        self.page_ranges.validate(total_pages)
    }
}

/// Target destination for a print job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintDestination {
    SystemPrinter { name: String },
    SaveAsPdf { filename: String },
}

impl PrintDestination {
    /// Creates a validated system printer destination.
    pub fn system_printer(name: &str) -> Result<Self, PrintError> {
        let normalized = normalize_printer_name(name)?;
        Ok(Self::SystemPrinter { name: normalized })
    }

    /// Creates a validated PDF export destination, appending `.pdf` when missing.
    pub fn save_as_pdf(filename: &str) -> Result<Self, PrintError> {
        let normalized = normalize_pdf_filename(filename)?;
        Ok(Self::SaveAsPdf {
            filename: normalized,
        })
    }

    /// Validates destination invariants.
    pub fn validate(&self) -> Result<(), PrintError> {
        match self {
            Self::SystemPrinter { name } => {
                let normalized = normalize_printer_name(name)?;
                if normalized != *name {
                    return Err(PrintError::InvalidDestination(
                        "printer name must be trimmed",
                    ));
                }
                Ok(())
            }
            Self::SaveAsPdf { filename } => {
                let normalized = normalize_pdf_filename(filename)?;
                if normalized != *filename {
                    return Err(PrintError::InvalidDestination(
                        "PDF filename must be normalized with a .pdf extension",
                    ));
                }
                Ok(())
            }
        }
    }
}

fn normalize_printer_name(name: &str) -> Result<String, PrintError> {
    if name.chars().any(char::is_control) {
        return Err(PrintError::InvalidDestination(
            "printer name contains control characters",
        ));
    }
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(PrintError::InvalidDestination("printer name is empty"));
    }
    if trimmed.len() > MAX_PRINTER_NAME_BYTES {
        return Err(PrintError::InvalidDestination("printer name is too long"));
    }
    Ok(trimmed.to_string())
}

fn normalize_pdf_filename(filename: &str) -> Result<String, PrintError> {
    if filename.chars().any(char::is_control) {
        return Err(PrintError::InvalidDestination(
            "PDF filename contains control characters",
        ));
    }
    let trimmed = filename.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return Err(PrintError::InvalidDestination("PDF filename is empty"));
    }
    if trimmed.starts_with('.') {
        return Err(PrintError::InvalidDestination(
            "PDF filename must not start with a dot",
        ));
    }
    if trimmed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || trimmed.contains("..") {
        return Err(PrintError::InvalidDestination(
            "PDF filename contains disallowed path or special characters",
        ));
    }

    let stem = trimmed.split('.').next().unwrap_or("");
    if stem.is_empty() || is_windows_reserved_stem(stem) {
        return Err(PrintError::InvalidDestination(
            "PDF filename uses a reserved device name",
        ));
    }

    let normalized = if trimmed.to_ascii_lowercase().ends_with(".pdf") {
        trimmed.to_string()
    } else {
        format!("{trimmed}.pdf")
    };
    if normalized.len() > MAX_PDF_FILENAME_BYTES {
        return Err(PrintError::InvalidDestination("PDF filename is too long"));
    }
    Ok(normalized)
}

/// Non-zero opaque identifier for a print job in a [`PrintManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PrintJobId(u64);

impl PrintJobId {
    /// Creates a [`PrintJobId`] if `raw` is non-zero.
    pub const fn new(raw: u64) -> Option<Self> {
        if raw == 0 {
            None
        } else {
            Some(Self(raw))
        }
    }

    /// Returns the underlying numeric identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for PrintJobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Lifecycle state for a print job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintJobState {
    Preparing,
    Ready {
        total_pages: u32,
    },
    Printing {
        pages_completed: u32,
        pages_to_print: u32,
        total_pages: u32,
    },
    Completed {
        pages_printed: u32,
        total_pages: u32,
    },
    Cancelled,
    Failed {
        reason: String,
    },
}

impl PrintJobState {
    /// Returns `true` when the job has not finished, cancelled, or failed.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Ready { .. } | Self::Printing { .. }
        )
    }

    /// Returns `true` when the job is in a terminal state.
    pub fn is_finished(&self) -> bool {
        !self.is_active()
    }
}

/// In-memory record of a browser print job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJob {
    pub id: PrintJobId,
    pub tab_id: u64,
    pub document_title: String,
    pub destination: PrintDestination,
    pub settings: PrintSettings,
    pub state: PrintJobState,
    pub is_private: bool,
    pub created_at_ms: u64,
}

/// Capacity bounds for [`PrintManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrintLimits {
    pub max_jobs: usize,
    pub max_pages_per_job: u32,
}

impl Default for PrintLimits {
    fn default() -> Self {
        Self {
            max_jobs: DEFAULT_MAX_PRINT_JOBS,
            max_pages_per_job: DEFAULT_MAX_PAGES_PER_JOB,
        }
    }
}

/// Bounded in-memory manager for print preview preparation and print jobs.
#[derive(Debug, Clone)]
pub struct PrintManager {
    limits: PrintLimits,
    jobs: Vec<PrintJob>,
    next_id: u64,
}

impl Default for PrintManager {
    fn default() -> Self {
        Self {
            limits: PrintLimits::default(),
            jobs: Vec::new(),
            next_id: 1,
        }
    }
}

impl PrintManager {
    /// Creates an empty manager with [`PrintLimits::default`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty manager with explicit non-zero bounds.
    pub fn with_limits(limits: PrintLimits) -> Result<Self, PrintError> {
        if limits.max_jobs == 0 {
            return Err(PrintError::MaxJobsZero);
        }
        if limits.max_pages_per_job == 0 {
            return Err(PrintError::MaxPagesZero);
        }
        Ok(Self {
            limits,
            jobs: Vec::new(),
            next_id: 1,
        })
    }

    /// Returns the configured limits.
    pub fn limits(&self) -> PrintLimits {
        self.limits
    }

    /// Returns all tracked print jobs in creation order.
    pub fn jobs(&self) -> &[PrintJob] {
        &self.jobs
    }

    /// Looks up a print job by ID.
    pub fn job(&self, id: PrintJobId) -> Option<&PrintJob> {
        self.jobs.iter().find(|job| job.id == id)
    }

    /// Returns all jobs associated with `tab_id`.
    pub fn jobs_for_tab(&self, tab_id: u64) -> Vec<&PrintJob> {
        self.jobs
            .iter()
            .filter(|job| job.tab_id == tab_id)
            .collect()
    }

    /// Creates a new print job in the `Preparing` state.
    pub fn create_job(
        &mut self,
        tab_id: u64,
        document_title: &str,
        destination: PrintDestination,
        settings: PrintSettings,
        is_private: bool,
        created_at_ms: u64,
    ) -> Result<PrintJobId, PrintError> {
        destination.validate()?;
        settings.validate_basics()?;

        if self.jobs.len() >= self.limits.max_jobs {
            let Some(evict_idx) = self.jobs.iter().position(|job| job.state.is_finished()) else {
                return Err(PrintError::TooManyActiveJobs {
                    max: self.limits.max_jobs,
                });
            };
            self.jobs.remove(evict_idx);
        }

        let id = PrintJobId::new(self.next_id).ok_or(PrintError::IdExhausted)?;
        self.next_id = self.next_id.checked_add(1).unwrap_or(0);

        let sanitized_title = sanitize_single_line(document_title, MAX_TITLE_BYTES);
        let title = if sanitized_title.is_empty() {
            "Untitled".to_string()
        } else {
            sanitized_title
        };

        self.jobs.push(PrintJob {
            id,
            tab_id,
            document_title: title,
            destination,
            settings,
            state: PrintJobState::Preparing,
            is_private,
            created_at_ms,
        });
        Ok(id)
    }

    /// Marks a `Preparing` job as `Ready` once document pagination yields `total_pages`.
    pub fn mark_ready(&mut self, id: PrintJobId, total_pages: u32) -> Result<(), PrintError> {
        if total_pages == 0 {
            return Err(PrintError::ZeroTotalPages);
        }
        if total_pages > self.limits.max_pages_per_job {
            return Err(PrintError::TooManyPages {
                total_pages,
                max: self.limits.max_pages_per_job,
            });
        }

        let job = self.job_mut(id)?;
        if !matches!(job.state, PrintJobState::Preparing) {
            return Err(PrintError::InvalidStateTransition(id));
        }
        job.settings.validate_for_total_pages(total_pages)?;
        job.state = PrintJobState::Ready { total_pages };
        Ok(())
    }

    /// Updates print settings for a `Preparing` or `Ready` job.
    pub fn update_settings(
        &mut self,
        id: PrintJobId,
        settings: PrintSettings,
    ) -> Result<(), PrintError> {
        let job = self.job_mut(id)?;
        match job.state {
            PrintJobState::Preparing => settings.validate_basics()?,
            PrintJobState::Ready { total_pages } => {
                settings.validate_for_total_pages(total_pages)?;
            }
            _ => return Err(PrintError::InvalidStateTransition(id)),
        }
        job.settings = settings;
        Ok(())
    }

    /// Transitions a `Ready` job into `Printing`, returning the number of selected pages.
    pub fn start_printing(&mut self, id: PrintJobId) -> Result<u32, PrintError> {
        let job = self.job_mut(id)?;
        let total_pages = match job.state {
            PrintJobState::Ready { total_pages } => total_pages,
            _ => return Err(PrintError::InvalidStateTransition(id)),
        };
        job.settings.validate_for_total_pages(total_pages)?;
        let pages_to_print = job.settings.page_ranges.selected_page_count(total_pages);
        if pages_to_print == 0 {
            return Err(PrintError::EmptyPageRange);
        }
        job.state = PrintJobState::Printing {
            pages_completed: 0,
            pages_to_print,
            total_pages,
        };
        Ok(pages_to_print)
    }

    /// Updates monotonic completed-page progress for a `Printing` job.
    pub fn record_page_progress(
        &mut self,
        id: PrintJobId,
        pages_completed: u32,
    ) -> Result<(), PrintError> {
        let job = self.job_mut(id)?;
        match &mut job.state {
            PrintJobState::Printing {
                pages_completed: current,
                pages_to_print,
                ..
            } => {
                if pages_completed < *current || pages_completed > *pages_to_print {
                    return Err(PrintError::InvalidPageProgress {
                        pages_completed,
                        current: *current,
                        pages_to_print: *pages_to_print,
                    });
                }
                *current = pages_completed;
                Ok(())
            }
            _ => Err(PrintError::InvalidStateTransition(id)),
        }
    }

    /// Marks a `Printing` job as `Completed` once all selected pages have been printed.
    pub fn complete_job(&mut self, id: PrintJobId) -> Result<(), PrintError> {
        let job = self.job_mut(id)?;
        match job.state {
            PrintJobState::Printing {
                pages_completed,
                pages_to_print,
                total_pages,
            } => {
                if pages_completed != pages_to_print {
                    return Err(PrintError::IncompletePrintJob {
                        pages_completed,
                        pages_to_print,
                    });
                }
                job.state = PrintJobState::Completed {
                    pages_printed: pages_to_print,
                    total_pages,
                };
                Ok(())
            }
            _ => Err(PrintError::InvalidStateTransition(id)),
        }
    }

    /// Cancels an active print job.
    pub fn cancel_job(&mut self, id: PrintJobId) -> Result<(), PrintError> {
        let job = self.job_mut(id)?;
        if !job.state.is_active() {
            return Err(PrintError::InvalidStateTransition(id));
        }
        job.state = PrintJobState::Cancelled;
        Ok(())
    }

    /// Marks an active print job as `Failed` with a sanitized single-line reason.
    pub fn fail_job(&mut self, id: PrintJobId, reason: &str) -> Result<(), PrintError> {
        let job = self.job_mut(id)?;
        if !job.state.is_active() {
            return Err(PrintError::InvalidStateTransition(id));
        }
        let sanitized = sanitize_single_line(reason, MAX_ERROR_BYTES);
        let message = if sanitized.is_empty() {
            "Print job failed".to_string()
        } else {
            sanitized
        };
        job.state = PrintJobState::Failed { reason: message };
        Ok(())
    }

    /// Cancels all active jobs belonging to `tab_id` and returns how many were cancelled.
    pub fn cancel_jobs_for_tab(&mut self, tab_id: u64) -> usize {
        let mut cancelled = 0;
        for job in &mut self.jobs {
            if job.tab_id == tab_id && job.state.is_active() {
                job.state = PrintJobState::Cancelled;
                cancelled += 1;
            }
        }
        cancelled
    }

    /// Removes all jobs associated with private browsing sessions and returns the count removed.
    pub fn clear_private_jobs(&mut self) -> usize {
        let before = self.jobs.len();
        self.jobs.retain(|job| !job.is_private);
        before - self.jobs.len()
    }

    /// Removes all terminal (`Completed`, `Cancelled`, `Failed`) jobs and returns the count removed.
    pub fn clear_finished_jobs(&mut self) -> usize {
        let before = self.jobs.len();
        self.jobs.retain(|job| job.state.is_active());
        before - self.jobs.len()
    }

    fn job_mut(&mut self, id: PrintJobId) -> Result<&mut PrintJob, PrintError> {
        self.jobs
            .iter_mut()
            .find(|job| job.id == id)
            .ok_or(PrintError::JobNotFound(id))
    }
}

/// Errors returned by print settings validation, page-range parsing, and job management.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintError {
    MaxJobsZero,
    MaxPagesZero,
    TooManyActiveJobs {
        max: usize,
    },
    JobNotFound(PrintJobId),
    InvalidStateTransition(PrintJobId),
    ZeroTotalPages,
    TooManyPages {
        total_pages: u32,
        max: u32,
    },
    InvalidCopies {
        copies: u16,
        max: u16,
    },
    InvalidPaperSize {
        width_mm: u16,
        height_mm: u16,
    },
    InvalidMargins,
    InvalidScale {
        percent: u16,
        min: u16,
        max: u16,
    },
    EmptyPageRange,
    InvalidPageRange,
    PageRangeInputTooLong {
        len: usize,
        max: usize,
    },
    TooManyPageRangeSegments {
        count: usize,
        max: usize,
    },
    PageOutOfBounds {
        page: u32,
        total_pages: u32,
    },
    InvalidDestination(&'static str),
    InvalidPageProgress {
        pages_completed: u32,
        current: u32,
        pages_to_print: u32,
    },
    IncompletePrintJob {
        pages_completed: u32,
        pages_to_print: u32,
    },
    IdExhausted,
}

impl fmt::Display for PrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxJobsZero => write!(f, "max_jobs must be greater than zero"),
            Self::MaxPagesZero => write!(f, "max_pages_per_job must be greater than zero"),
            Self::TooManyActiveJobs { max } => write!(f, "active print job limit ({max}) reached"),
            Self::JobNotFound(id) => write!(f, "print job {id} not found"),
            Self::InvalidStateTransition(id) => {
                write!(f, "invalid state transition for print job {id}")
            }
            Self::ZeroTotalPages => write!(f, "document must contain at least one page"),
            Self::TooManyPages { total_pages, max } => {
                write!(f, "page count {total_pages} exceeds limit of {max}")
            }
            Self::InvalidCopies { copies, max } => {
                write!(f, "copy count {copies} must be between 1 and {max}")
            }
            Self::InvalidPaperSize {
                width_mm,
                height_mm,
            } => write!(
                f,
                "custom paper size {width_mm}x{height_mm}mm is outside {MIN_CUSTOM_PAPER_MM}..={MAX_CUSTOM_PAPER_MM}mm"
            ),
            Self::InvalidMargins => write!(f, "margins exceed printable paper dimensions"),
            Self::InvalidScale { percent, min, max } => {
                write!(f, "scale {percent}% must be between {min}% and {max}%")
            }
            Self::EmptyPageRange => write!(f, "page range selection cannot be empty"),
            Self::InvalidPageRange => write!(f, "invalid page range syntax or order"),
            Self::PageRangeInputTooLong { len, max } => {
                write!(f, "page range input length {len} exceeds {max} bytes")
            }
            Self::TooManyPageRangeSegments { count, max } => {
                write!(f, "page range segment count {count} exceeds {max}")
            }
            Self::PageOutOfBounds { page, total_pages } => {
                write!(f, "page {page} exceeds document page count {total_pages}")
            }
            Self::InvalidDestination(reason) => write!(f, "invalid print destination: {reason}"),
            Self::InvalidPageProgress {
                pages_completed,
                current,
                pages_to_print,
            } => write!(
                f,
                "invalid page progress {pages_completed} (current {current}, total {pages_to_print})"
            ),
            Self::IncompletePrintJob {
                pages_completed,
                pages_to_print,
            } => write!(
                f,
                "cannot complete print job: {pages_completed} of {pages_to_print} pages printed"
            ),
            Self::IdExhausted => write!(f, "print job identifier space exhausted"),
        }
    }
}

impl std::error::Error for PrintError {}

fn is_windows_reserved_stem(stem: &str) -> bool {
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

fn sanitize_single_line(input: &str, max_bytes: usize) -> String {
    let cleaned: String = input
        .chars()
        .filter_map(|ch| {
            if ch.is_control() {
                matches!(ch, '\n' | '\r' | '\t').then_some(' ')
            } else {
                Some(ch)
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_utf8_bytes(&collapsed, max_bytes)
        .trim_end()
        .to_string()
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_job_id_rejects_zero_and_formats() {
        assert_eq!(PrintJobId::new(0), None);
        let id = PrintJobId::new(42).unwrap();
        assert_eq!(id.get(), 42);
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn default_settings_are_valid_and_cover_all_pages() {
        let settings = PrintSettings::default();
        assert!(settings.validate_basics().is_ok());
        assert!(settings.validate_for_total_pages(1).is_ok());
        assert!(settings.validate_for_total_pages(12).is_ok());
        assert_eq!(settings.page_ranges.selected_page_count(12), 12);
        assert!(settings.page_ranges.contains_page(1));
        assert!(!settings.page_ranges.contains_page(0));
    }

    #[test]
    fn paper_size_and_orientation_dimensions_behave_as_expected() {
        assert_eq!(PaperSize::A4.dimensions_mm(), (210, 297));
        assert_eq!(
            PaperSize::A4.oriented_dimensions_mm(PageOrientation::Landscape),
            (297, 210)
        );
        let custom = PaperSize::custom(150, 200).unwrap();
        assert_eq!(custom.dimensions_mm(), (150, 200));

        assert_eq!(
            PaperSize::custom(9, 200),
            Err(PrintError::InvalidPaperSize {
                width_mm: 9,
                height_mm: 200
            })
        );
        assert_eq!(
            PaperSize::custom(200, 2_001),
            Err(PrintError::InvalidPaperSize {
                width_mm: 200,
                height_mm: 2_001
            })
        );
    }

    #[test]
    fn margins_validation_respects_orientation_and_overflow() {
        let margins = PrintMargins::Custom {
            top_mm: 120,
            right_mm: 10,
            bottom_mm: 120,
            left_mm: 10,
        };
        assert!(margins
            .validate_for_paper(PaperSize::A4, PageOrientation::Portrait)
            .is_ok());
        assert_eq!(
            margins.validate_for_paper(PaperSize::A4, PageOrientation::Landscape),
            Err(PrintError::InvalidMargins)
        );

        let overflowing = PrintMargins::Custom {
            top_mm: u16::MAX,
            right_mm: 0,
            bottom_mm: 1,
            left_mm: 0,
        };
        assert_eq!(
            overflowing.validate_for_paper(PaperSize::Letter, PageOrientation::Portrait),
            Err(PrintError::InvalidMargins)
        );
    }

    #[test]
    fn scale_and_copies_bounds_are_enforced() {
        assert!(PrintScale::percent(10).is_ok());
        assert!(PrintScale::percent(200).is_ok());
        assert!(PrintScale::FitToPage.validate().is_ok());
        assert_eq!(
            PrintScale::percent(9),
            Err(PrintError::InvalidScale {
                percent: 9,
                min: MIN_SCALE_PERCENT,
                max: MAX_SCALE_PERCENT
            })
        );
        assert_eq!(
            PrintScale::percent(201),
            Err(PrintError::InvalidScale {
                percent: 201,
                min: MIN_SCALE_PERCENT,
                max: MAX_SCALE_PERCENT
            })
        );

        let zero_copies = PrintSettings {
            copies: 0,
            ..PrintSettings::default()
        };
        assert_eq!(
            zero_copies.validate_basics(),
            Err(PrintError::InvalidCopies {
                copies: 0,
                max: MAX_COPIES
            })
        );

        let too_many_copies = PrintSettings {
            copies: MAX_COPIES + 1,
            ..PrintSettings::default()
        };
        assert_eq!(
            too_many_copies.validate_basics(),
            Err(PrintError::InvalidCopies {
                copies: MAX_COPIES + 1,
                max: MAX_COPIES
            })
        );
    }

    #[test]
    fn parse_page_ranges_normalizes_sorts_and_merges() {
        let selection = parse_page_ranges("8, 1 - 3, 2-4, 5, 10-10", 12).unwrap();
        assert_eq!(
            selection,
            PageRangeSelection::Ranges(vec![
                PageRange { start: 1, end: 5 },
                PageRange { start: 8, end: 8 },
                PageRange { start: 10, end: 10 },
            ])
        );
        assert_eq!(selection.selected_page_count(12), 7);
        assert!(selection.contains_page(4));
        assert!(!selection.contains_page(6));
        assert!(selection.contains_page(8));
    }

    #[test]
    fn parse_page_ranges_rejects_malformed_and_out_of_bounds_inputs() {
        assert_eq!(parse_page_ranges("1", 0), Err(PrintError::ZeroTotalPages));
        assert_eq!(parse_page_ranges("   ", 5), Err(PrintError::EmptyPageRange));
        assert_eq!(
            parse_page_ranges("1\n2", 5),
            Err(PrintError::InvalidPageRange)
        );
        assert_eq!(parse_page_ranges("0", 5), Err(PrintError::InvalidPageRange));
        assert_eq!(
            parse_page_ranges("5-3", 5),
            Err(PrintError::InvalidPageRange)
        );
        assert_eq!(
            parse_page_ranges("1--3", 5),
            Err(PrintError::InvalidPageRange)
        );
        assert_eq!(
            parse_page_ranges("-2", 5),
            Err(PrintError::InvalidPageRange)
        );
        assert_eq!(
            parse_page_ranges("2-", 5),
            Err(PrintError::InvalidPageRange)
        );
        assert_eq!(
            parse_page_ranges("1,,2", 5),
            Err(PrintError::InvalidPageRange)
        );
        assert_eq!(
            parse_page_ranges("1-6", 5),
            Err(PrintError::PageOutOfBounds {
                page: 6,
                total_pages: 5
            })
        );

        let too_long = "1,".repeat(MAX_RANGE_INPUT_BYTES);
        assert!(matches!(
            parse_page_ranges(&too_long, 5),
            Err(PrintError::PageRangeInputTooLong { .. })
        ));

        let too_many_segments = vec!["1"; MAX_RANGE_SEGMENTS + 1].join(",");
        assert_eq!(
            parse_page_ranges(&too_many_segments, 5),
            Err(PrintError::TooManyPageRangeSegments {
                count: MAX_RANGE_SEGMENTS + 1,
                max: MAX_RANGE_SEGMENTS
            })
        );
    }

    #[test]
    fn destination_validation_enforces_security_boundaries() {
        assert_eq!(
            PrintDestination::save_as_pdf("quarterly report"),
            Ok(PrintDestination::SaveAsPdf {
                filename: "quarterly report.pdf".to_string()
            })
        );
        assert_eq!(
            PrintDestination::save_as_pdf("Summary.PDF"),
            Ok(PrintDestination::SaveAsPdf {
                filename: "Summary.PDF".to_string()
            })
        );

        for unsafe_name in [
            "",
            "   ",
            ".",
            "..",
            ".hidden.pdf",
            "../secret.pdf",
            "..\\secret.pdf",
            "dir/file.pdf",
            "C:file.pdf",
            "bad\0name.pdf",
            "con",
            "NUL.pdf",
            "lpt1.tar.pdf",
        ] {
            assert!(
                PrintDestination::save_as_pdf(unsafe_name).is_err(),
                "expected rejection for {unsafe_name:?}"
            );
        }

        let long_pdf = "a".repeat(MAX_PDF_FILENAME_BYTES);
        assert!(PrintDestination::save_as_pdf(&long_pdf).is_err());

        assert!(PrintDestination::system_printer("Office Laser").is_ok());
        assert!(PrintDestination::system_printer("   ").is_err());
        assert!(PrintDestination::system_printer("Printer\x1b[0m").is_err());
        let long_printer = "p".repeat(MAX_PRINTER_NAME_BYTES + 1);
        assert!(PrintDestination::system_printer(&long_printer).is_err());
    }

    #[test]
    fn print_job_lifecycle_happy_path_with_page_ranges() {
        let mut manager = PrintManager::new();
        let dest = PrintDestination::save_as_pdf("article").unwrap();
        let id = manager
            .create_job(
                7,
                "Rust Browser Architecture",
                dest,
                PrintSettings::default(),
                false,
                1_000,
            )
            .unwrap();

        assert_eq!(manager.job(id).unwrap().state, PrintJobState::Preparing);

        manager.mark_ready(id, 10).unwrap();
        assert_eq!(
            manager.job(id).unwrap().state,
            PrintJobState::Ready { total_pages: 10 }
        );

        let updated_settings = PrintSettings {
            page_ranges: parse_page_ranges("2-4, 7", 10).unwrap(),
            color_mode: PrintColorMode::Grayscale,
            duplex: DuplexMode::LongEdge,
            ..PrintSettings::default()
        };
        manager.update_settings(id, updated_settings).unwrap();

        let pages_to_print = manager.start_printing(id).unwrap();
        assert_eq!(pages_to_print, 4);
        assert_eq!(
            manager.job(id).unwrap().state,
            PrintJobState::Printing {
                pages_completed: 0,
                pages_to_print: 4,
                total_pages: 10
            }
        );

        manager.record_page_progress(id, 2).unwrap();
        manager.record_page_progress(id, 4).unwrap();
        manager.complete_job(id).unwrap();
        assert_eq!(
            manager.job(id).unwrap().state,
            PrintJobState::Completed {
                pages_printed: 4,
                total_pages: 10
            }
        );
    }

    #[test]
    fn print_job_rejects_invalid_transitions_and_progress() {
        let mut manager = PrintManager::with_limits(PrintLimits {
            max_jobs: 4,
            max_pages_per_job: 50,
        })
        .unwrap();
        let id = manager
            .create_job(
                1,
                "Doc",
                PrintDestination::system_printer("Default").unwrap(),
                PrintSettings::default(),
                false,
                10,
            )
            .unwrap();

        assert_eq!(
            manager.start_printing(id),
            Err(PrintError::InvalidStateTransition(id))
        );
        assert_eq!(manager.mark_ready(id, 0), Err(PrintError::ZeroTotalPages));
        assert_eq!(
            manager.mark_ready(id, 51),
            Err(PrintError::TooManyPages {
                total_pages: 51,
                max: 50
            })
        );

        manager.mark_ready(id, 5).unwrap();
        manager.start_printing(id).unwrap();
        assert_eq!(
            manager.update_settings(id, PrintSettings::default()),
            Err(PrintError::InvalidStateTransition(id))
        );

        manager.record_page_progress(id, 3).unwrap();
        assert_eq!(
            manager.record_page_progress(id, 2),
            Err(PrintError::InvalidPageProgress {
                pages_completed: 2,
                current: 3,
                pages_to_print: 5
            })
        );
        assert_eq!(
            manager.record_page_progress(id, 6),
            Err(PrintError::InvalidPageProgress {
                pages_completed: 6,
                current: 3,
                pages_to_print: 5
            })
        );
        assert_eq!(
            manager.complete_job(id),
            Err(PrintError::IncompletePrintJob {
                pages_completed: 3,
                pages_to_print: 5
            })
        );
    }

    #[test]
    fn manager_evicts_finished_jobs_and_rejects_active_overflow() {
        let mut manager = PrintManager::with_limits(PrintLimits {
            max_jobs: 2,
            max_pages_per_job: 100,
        })
        .unwrap();
        let dest = PrintDestination::system_printer("Printer").unwrap();

        let id1 = manager
            .create_job(1, "One", dest.clone(), PrintSettings::default(), false, 1)
            .unwrap();
        let id2 = manager
            .create_job(2, "Two", dest.clone(), PrintSettings::default(), false, 2)
            .unwrap();

        assert_eq!(
            manager.create_job(3, "Three", dest.clone(), PrintSettings::default(), false, 3),
            Err(PrintError::TooManyActiveJobs { max: 2 })
        );

        manager.cancel_job(id1).unwrap();
        let id3 = manager
            .create_job(3, "Three", dest, PrintSettings::default(), false, 3)
            .unwrap();

        assert!(manager.job(id1).is_none());
        assert!(manager.job(id2).is_some());
        assert!(manager.job(id3).is_some());
    }

    #[test]
    fn private_and_tab_cleanup_and_sanitization_work() {
        let mut manager = PrintManager::new();
        let dest = PrintDestination::save_as_pdf("output").unwrap();

        let private_id = manager
            .create_job(
                10,
                "  Secret\n\tPage\u{0007}  ",
                dest.clone(),
                PrintSettings::default(),
                true,
                100,
            )
            .unwrap();
        let public_id = manager
            .create_job(
                10,
                "   ",
                dest.clone(),
                PrintSettings::default(),
                false,
                101,
            )
            .unwrap();
        let other_tab_id = manager
            .create_job(11, "Other", dest, PrintSettings::default(), false, 102)
            .unwrap();

        assert_eq!(
            manager.job(private_id).unwrap().document_title,
            "Secret Page"
        );
        assert_eq!(manager.job(public_id).unwrap().document_title, "Untitled");
        assert_eq!(manager.jobs_for_tab(10).len(), 2);

        manager
            .fail_job(other_tab_id, "  spooler\nerror\x1b ")
            .unwrap();
        assert_eq!(
            manager.job(other_tab_id).unwrap().state,
            PrintJobState::Failed {
                reason: "spooler error".to_string()
            }
        );

        assert_eq!(manager.clear_private_jobs(), 1);
        assert!(manager.job(private_id).is_none());

        assert_eq!(manager.cancel_jobs_for_tab(10), 1);
        assert_eq!(manager.clear_finished_jobs(), 2);
        assert!(manager.jobs().is_empty());
    }
}
