// 前端产物变化时重新嵌入。
fn main() {
    println!("cargo:rerun-if-changed=../../web/dist");
}
