#![forbid(unsafe_code)]

use std::sync::Arc;

use pyo3::prelude::*;
use pyo3::types::PyTuple;
use tracing::Metadata;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::util::SubscriberInitExt;

pub fn init_log() -> PyResult<()> {
    Python::with_gil(|py| {
        let make_writer = PythonLogMakeWriter::new(py)?;
        let subscriber = tracing_subscriber::fmt()
            .with_writer(make_writer)
            .with_target(false)
            .with_level(false)
            .without_time()
            .finish();
        subscriber.init();
        Ok(())
    })
}

pub struct PythonLogMakeWriter {
    logging: Arc<Py<PyModule>>,
}

impl PythonLogMakeWriter {
    pub fn new(py: Python<'_>) -> PyResult<Self> {
        let logging = py.import("logging")?.unbind();
        Ok(Self {
            logging: logging.into(),
        })
    }
}

impl<'a> MakeWriter<'a> for PythonLogMakeWriter {
    type Writer = SimplePyLogWriter;

    // This isn't used I think
    fn make_writer(&'a self) -> Self::Writer {
        SimplePyLogWriter {
            logging: self.logging.clone(),

            py_log_level: 50,
            py_target: "".into(),
            py_file: "".into(),
            py_line: 0,
        }
    }

    fn make_writer_for(&'a self, meta: &Metadata<'_>) -> Self::Writer {
        let level = meta.level();
        let py_target = meta.target().replace("::", ".");
        let py_file = meta.file().unwrap_or("unkown").into();
        let py_line = meta.line().unwrap_or_default();
        SimplePyLogWriter {
            logging: self.logging.clone(),

            py_log_level: map_level(*level),
            py_target: py_target,
            py_file: py_file,
            py_line: py_line,
        }
    }
}

pub struct SimplePyLogWriter {
    logging: Arc<Py<PyModule>>,

    py_log_level: usize,
    py_target: String,
    py_file: String,
    py_line: u32,
}

impl SimplePyLogWriter {
    fn log_inner(&self, py: Python<'_>, msg: &str) -> PyResult<()> {
        let logger = self
            .logging
            .bind(py)
            .getattr("getLogger")?
            .call1((&self.py_target,))?;

        // We need to check for this ourselves. For some reason, the logger.handle does not check
        // it. And besides, we can save ourselves few python calls if it's turned off.
        if is_enabled_for(&logger, self.py_log_level)? {
            let none = py.None();
            // TODO: kv pairs, if enabled as a feature?
            let record = logger.call_method1(
                "makeRecord",
                (
                    &self.py_target,
                    self.py_log_level,
                    &self.py_file,
                    self.py_line,
                    msg,
                    PyTuple::empty(py), // args
                    &none,              // exc_info
                ),
            )?;
            logger.call_method1("handle", (record,))?;
        }
        Ok(())
    }
}

impl std::io::Write for SimplePyLogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let msg = str::from_utf8(buf)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;

        Python::with_gil(|py| {
            let maybe_existing_exception = PyErr::take(py);

            match self.log_inner(py, msg) {
                Ok(_) => {}
                Err(e) => {
                    e.restore(py);
                }
            }

            if let Some(e) = maybe_existing_exception {
                e.restore(py);
            }
        });

        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        todo!()
    }
}

fn map_level(level: tracing::Level) -> usize {
    match level {
        tracing::Level::ERROR => 40,
        tracing::Level::WARN => 30,
        tracing::Level::INFO => 20,
        tracing::Level::DEBUG => 10,
        tracing::Level::TRACE => 5,
    }
}

fn is_enabled_for(logger: &Bound<'_, PyAny>, level: usize) -> PyResult<bool> {
    logger.call_method1("isEnabledFor", (level,))?.is_truthy()
}
