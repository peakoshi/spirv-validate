pub struct Fixture {
    pub words: Vec<u32>,
}

impl Fixture {
    pub fn new(version: u32, bound: u32) -> Self {
        let mut fixture = Self {
            words: vec![0x0723_0203, version, 0, bound, 0],
        };
        fixture.emit(17, &[1]); // Shader
        fixture.emit(14, &[0, 1]); // Logical GLSL450
        fixture
    }

    pub fn emit(&mut self, opcode: u16, operands: &[u32]) -> usize {
        let offset = self.words.len();
        let count = u16::try_from(operands.len() + 1).expect("synthetic instruction word count");
        self.words
            .push((u32::from(count) << 16) | u32::from(opcode));
        self.words.extend_from_slice(operands);
        offset
    }
}

pub fn compute() -> (Fixture, usize) {
    let mut m = Fixture::new(0x0001_0500, 5);
    m.emit(15, &[5, 3, 0x6e69_616d, 0]); // GLCompute %3 "main"
    let mode = m.emit(16, &[3, 17, 1, 1, 1]); // LocalSize 1 1 1
    m.emit(19, &[1]); // void
    m.emit(33, &[2, 1]); // void()
    m.emit(54, &[1, 3, 0, 2]); // function
    m.emit(248, &[4]);
    m.emit(253, &[]);
    m.emit(56, &[]);
    (m, mode)
}

pub fn vertex() -> (Fixture, usize) {
    let mut m = Fixture::new(0x0001_0600, 12);
    m.emit(15, &[0, 8, 0x6e69_616d, 0, 7]); // Vertex %8 "main" %7
    m.emit(71, &[7, 11, 0]); // %7 BuiltIn Position
    m.emit(19, &[1]);
    m.emit(33, &[2, 1]);
    m.emit(22, &[3, 32]);
    m.emit(23, &[4, 3, 4]);
    m.emit(32, &[5, 3, 4]); // Output pointer to vec4<f32>
    m.emit(43, &[3, 6, 0]);
    m.emit(43, &[3, 10, 1.0f32.to_bits()]);
    m.emit(59, &[5, 7, 3]);
    m.emit(54, &[1, 8, 0, 2]);
    m.emit(248, &[9]);
    let position = 11;
    m.emit(80, &[4, position, 6, 6, 6, 10]); // (0, 0, 0, 1)
    let store = m.emit(62, &[7, position]);
    m.emit(253, &[]);
    m.emit(56, &[]);
    (m, store)
}
