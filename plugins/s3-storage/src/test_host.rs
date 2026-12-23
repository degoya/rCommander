//! The contract's side of [`Fake`]: the host interfaces over its server.

use super::*;

impl Host for Fake {
    fn log(&mut self, level: &str, message: &str) {
        self.logged.push(format!("{level}: {message}"));
    }

    fn source_size(&mut self, src: Source) -> u64 {
        assert_eq!(src, SRC);
        self.source.len() as u64
    }

    fn should_stop(&mut self) -> bool {
        self.stop_after
            .is_some_and(|most| self.requests.len() >= most)
    }

    fn field(&mut self, name: &str) -> Option<String> {
        self.fields.get(name).cloned()
    }

    fn http(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse, Failure> {
        self.answer(method, url, headers, body)
    }

    fn send(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Source,
        offset: u64,
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        assert_eq!(body, SRC);
        assert!(length <= crate::types::MAX_SEND_BYTES);
        if self.should_stop() {
            return Err(cancelled());
        }
        let from = usize::try_from(offset).expect("offset");
        let to = from + usize::try_from(length).expect("length");
        let part = self.source[from..to].to_vec();
        self.answer(method, url, headers, &part)
    }

    fn receive(
        &mut self,
        url: &str,
        headers: &[(String, String)],
        out: Sink,
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        assert_eq!(out, OUT);
        if self.should_stop() {
            return Err(cancelled());
        }
        let mut answer = self.answer("GET", url, headers, &[])?;
        if (200..300).contains(&answer.status) {
            if answer.body.len() as u64 > length {
                return Err(Failure::coded(FailureKind::Io, "plugin_http_too_large"));
            }
            self.sink = std::mem::take(&mut answer.body);
        }
        Ok(answer)
    }

    fn committed(&mut self, _out: Sink) -> u64 {
        self.sink.len() as u64
    }
}

/// What the host answers a transfer once the person stopped the call; `http` still goes out.
fn cancelled() -> Failure {
    Failure::coded(FailureKind::Cancelled, "plugin_cancelled")
}
