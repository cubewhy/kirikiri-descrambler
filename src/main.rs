use anyhow::{Context, Result, anyhow};
use byteorder::{LittleEndian, ReadBytesExt};
use clap::Parser;
use flate2::read::ZlibDecoder;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    #[arg(required = true)]
    input_file: PathBuf,

    #[arg(short, long)]
    output_file: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();

    let file = File::open(&args.input_file)
        .with_context(|| format!("failed to open input file: {:?}", args.input_file))?;

    let reader = BufReader::new(file);

    let decoded_string = descramble(reader)?;

    if let Some(output_path) = args.output_file {
        let mut output_file = File::create(&output_path)
            .with_context(|| format!("failed to create file: {:?}", output_path))?;
        output_file.write_all(decoded_string.as_bytes())?;
        println!("Completed: {:?}", output_path);
    } else {
        println!("{}", decoded_string);
    }

    Ok(())
}

pub fn descramble(mut reader: impl Read) -> Result<String> {
    let mut magic = [0u8; 2];
    reader.read_exact(&mut magic)?;
    if magic != [0xFE, 0xFE] {
        return Err(anyhow!(
            "Bad Magic number, probably is not a Kirikiri data file (expected FE FE)"
        ));
    }

    let mode = reader.read_u8()?;

    let mut bom = [0u8; 2];
    reader.read_exact(&mut bom)?;
    if bom != [0xFF, 0xFE] {
        return Err(anyhow!("Invalid BOM, file is not UTF-16 LE"));
    }

    let utf16_bytes = match mode {
        0 => descramble_mode0(&mut reader),
        1 => descramble_mode1(&mut reader),
        2 => decompress(&mut reader),
        _ => Err(anyhow!("unsupported scram mode: {}", mode)),
    }?;

    let utf16_chars: Vec<u16> = utf16_bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();

    String::from_utf16(&utf16_chars).with_context(|| "Failed to parse utf-16 as string")
}

fn descramble_mode0(reader: &mut impl Read) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.read_to_end(&mut data)?;

    for chunk in data.chunks_exact_mut(2) {
        // C# logic:
        // if (data[i + 1] == 0 && data[i] < 0x20) continue;
        if chunk[1] == 0 && chunk[0] < 0x20 {
            continue;
        }

        // C# logic:
        // data[i + 1] ^= (byte)(data[i] & 0xFE);
        // data[i] ^= 1;
        chunk[1] ^= chunk[0] & 0xFE;
        chunk[0] ^= 1;
    }

    Ok(data)
}

fn descramble_mode1(reader: &mut impl Read) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.read_to_end(&mut data)?;

    for chunk in data.chunks_exact_mut(2) {
        let mut c = u16::from_le_bytes([chunk[0], chunk[1]]);

        // C# logic:
        // c = (char)(((c & 0xAAAA) >> 1) | ((c & 0x5555) << 1));
        c = ((c & 0xAAAA) >> 1) | ((c & 0x5555) << 1);

        let new_bytes = c.to_le_bytes();
        chunk[0] = new_bytes[0];
        chunk[1] = new_bytes[1];
    }

    Ok(data)
}

fn decompress(reader: &mut impl Read) -> Result<Vec<u8>> {
    let compressed_length = reader.read_i64::<LittleEndian>()?;
    let uncompressed_length = reader.read_i64::<LittleEndian>()?;
    let _zlib_header = reader.read_i16::<LittleEndian>()?;

    let limited_reader = reader.take(compressed_length as u64);

    let mut decoder = ZlibDecoder::new(limited_reader);

    let mut uncompressed_data = Vec::with_capacity(uncompressed_length as usize);
    decoder.read_to_end(&mut uncompressed_data)?;

    if uncompressed_data.len() != uncompressed_length as usize {
        return Err(anyhow!(
            "Size doesn't match: expected {}, but {}",
            uncompressed_length,
            uncompressed_data.len()
        ));
    }

    Ok(uncompressed_data)
}
