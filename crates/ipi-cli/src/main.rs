use std::string;

fn main() -> ipi_core::Result<()> {
    println!("IPI CLI — {}", ipi_core::version_note());

    let mut _model = ipi_core::EmbeddingModel::load_default()?;
    let output: Vec<i32> = _model.embed("blah")?;

    let output_string: String = output
        .iter()
        .map(string::ToString::to_string)
        .collect::<Vec<String>>()
        .join(", ");

    println!("{output_string}");

    Ok(())
}
