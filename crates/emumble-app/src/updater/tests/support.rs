use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use crate::updater::{HttpResponse, UpdateError, UpdateHttp};

type MockFuture = Pin<Box<dyn Future<Output = Result<HttpResponse, UpdateError>> + Send + 'static>>;

pub(crate) struct MockHttp {
    routes: HashMap<String, Result<HttpResponse, UpdateError>>,
    requests: Mutex<Vec<(String, usize)>>,
}

impl MockHttp {
    pub(crate) fn new(routes: HashMap<String, Result<HttpResponse, UpdateError>>) -> Arc<Self> {
        Arc::new(Self {
            routes,
            requests: Mutex::new(Vec::new()),
        })
    }

    pub(crate) fn requests(&self) -> Vec<(String, usize)> {
        self.requests.lock().expect("requests lock").clone()
    }
}

impl UpdateHttp for MockHttp {
    fn get(&self, url: String, max_bytes: usize) -> MockFuture {
        self.requests
            .lock()
            .expect("requests lock")
            .push((url.clone(), max_bytes));
        let response = self
            .routes
            .get(&url)
            .cloned()
            .unwrap_or_else(|| Err(UpdateError::Http(format!("unexpected URL {url}"))));
        Box::pin(async move { response })
    }
}

pub(crate) fn ok_response(body: impl Into<Vec<u8>>) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: Vec::new(),
        body: body.into(),
    }
}
