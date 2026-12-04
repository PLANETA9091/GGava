fn main() {
    let v = f64::from_bits(1);
    let mut buf = ryu::Buffer::new();
    println!("ryu f64 bits1: {}", buf.format_finite(v));
    let f = f32::from_bits(1);
    println!("ryu f32 bits1: {}", buf.format_finite(f));
}
