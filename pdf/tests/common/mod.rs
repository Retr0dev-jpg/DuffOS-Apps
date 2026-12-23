//! Documents put together by hand, so that a test can say in a few words what is
//! on a page, and can write what no program writes.

/// A document of one page while it is being written. The first three objects are
/// the catalogue, the list of pages and the page.
pub struct Paper {
    objects: Vec<Vec<u8>>,
    size: (f64, f64),
    page: String,
}

impl Paper {
    /// `page` is what the dictionary of the page has beside its size and its
    /// contents, such as its `/Resources`.
    pub fn new(width: f64, height: f64, page: &str) -> Self {
        Self { objects: vec![Vec::new(); 3], size: (width, height), page: page.into() }
    }

    /// Adds an object and gives its number; the first one has the number 4.
    pub fn object(&mut self, text: &str) -> usize {
        self.objects.push(text.into());
        self.objects.len()
    }

    /// The same for a stream. `entries` is what its dictionary has beside the length.
    pub fn stream(&mut self, entries: &str, data: impl AsRef<[u8]>) -> usize {
        let data = data.as_ref();
        let mut object = format!("<< {entries} /Length {} >>\nstream\n", data.len()).into_bytes();
        object.extend(data);
        object.extend(b"\nendstream");
        self.objects.push(object);
        self.objects.len()
    }

    /// The whole file, with this on its page.
    pub fn finish(mut self, content: impl AsRef<[u8]>) -> Vec<u8> {
        let content = self.stream("", content);
        let (width, height) = self.size;
        self.objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".into();
        self.objects[1] = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into();
        self.objects[2] = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Contents {content} 0 R {} >>",
            self.page
        )
        .into();

        let mut file = b"%PDF-1.7\n".to_vec();
        let mut places = Vec::new();
        for (number, object) in self.objects.iter().enumerate() {
            places.push(file.len());
            file.extend(format!("{} 0 obj\n", number + 1).bytes());
            file.extend(object);
            file.extend(b"\nendobj\n");
        }
        let table = file.len();
        file.extend(format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1).bytes());
        for place in &places {
            file.extend(format!("{place:010} 00000 n \n").bytes());
        }
        let entries = format!("<< /Size {} /Root 1 0 R >>", places.len() + 1);
        file.extend(format!("trailer\n{entries}\nstartxref\n{table}\n%%EOF\n").bytes());
        file
    }
}
