//! Native OS print bridge seam consuming vector PDF output (ADR-0039 §3).

use std::sync::{Arc, Mutex};

use crate::encoder::PdfDocumentBytes;

/// Metadata for a native OS print job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJobSpec {
    pub job_name: String,
    pub copies: u16,
    pub duplex: bool,
}

impl PrintJobSpec {
    pub fn new(job_name: impl Into<String>) -> Self {
        Self {
            job_name: job_name.into(),
            copies: 1,
            duplex: false,
        }
    }
}

/// Result returned by a [`NativePrintBridge`] implementation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintOutcome {
    Submitted {
        job_id: String,
        pages: usize,
        bytes: usize,
    },
    Cancelled,
}

/// Platform-agnostic print submission bridge allowing desktop/mobile hosts to route generated
/// searchable vector PDFs into macOS `NSPrintOperation`, Windows Print API, Linux CUPS Portal,
/// or mobile print sheets without leaking OS SDKs into Layer 4.
pub trait NativePrintBridge: Send + Sync {
    fn submit_pdf(
        &self,
        spec: &PrintJobSpec,
        pdf: &PdfDocumentBytes,
    ) -> Result<PrintOutcome, String>;
}

/// Deterministic headless in-memory print bridge for offline tests and previews.
#[derive(Debug, Default, Clone)]
pub struct MockPrintBridge {
    submitted: Arc<Mutex<Vec<(PrintJobSpec, usize, usize)>>>,
    cancel_next: Arc<Mutex<bool>>,
}

impl MockPrintBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_cancel_next(&self, cancel: bool) {
        if let Ok(mut guard) = self.cancel_next.lock() {
            *guard = cancel;
        }
    }

    pub fn submitted_jobs(&self) -> Vec<(PrintJobSpec, usize, usize)> {
        self.submitted.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl NativePrintBridge for MockPrintBridge {
    fn submit_pdf(
        &self,
        spec: &PrintJobSpec,
        pdf: &PdfDocumentBytes,
    ) -> Result<PrintOutcome, String> {
        if !pdf.bytes.starts_with(b"%PDF-1.") {
            return Err("invalid PDF header submitted to print bridge".to_string());
        }
        if self.cancel_next.lock().is_ok_and(|g| *g) {
            return Ok(PrintOutcome::Cancelled);
        }
        let mut guard = self
            .submitted
            .lock()
            .map_err(|_| "print bridge mutex poisoned".to_string())?;
        let seq = guard.len() + 1;
        guard.push((spec.clone(), pdf.page_count, pdf.bytes.len()));
        Ok(PrintOutcome::Submitted {
            job_id: format!("mock-print-{seq}"),
            pages: pdf.page_count,
            bytes: pdf.bytes.len(),
        })
    }
}
