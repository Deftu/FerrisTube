// What the words are recognized with. It has to be downloaded first.
pub struct Model {
    pub file: &'static str,
    // A fixed revision, so that the file never changes.
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub const MODEL: Model = Model {
    file: "ggml-base-q5_1.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin",
    size: 59_707_625,
    sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
};
