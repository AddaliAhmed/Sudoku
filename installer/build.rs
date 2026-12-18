use std::env;
use std::fs;
use std::path::PathBuf;

fn write_dir_header(buf: &mut Vec<u8>, id_entries: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&id_entries.to_le_bytes());
}

fn write_dir_entry(buf: &mut Vec<u8>, id: u32, offset: u32, is_dir: bool) {
    buf.extend_from_slice(&id.to_le_bytes());
    let val = if is_dir { 0x8000_0000 | offset } else { offset };
    buf.extend_from_slice(&val.to_le_bytes());
}

fn align4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn parse_ico(ico: &[u8]) -> (Vec<[u8; 6]>, Vec<Vec<u8>>) {
    assert!(ico.len() >= 6, "invalid ico file");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut headers = Vec::with_capacity(count);
    let mut images = Vec::with_capacity(count);

    for i in 0..count {
        let base = 6 + i * 16;
        let w = ico[base];
        let h = ico[base + 1];
        let colors = ico[base + 2];
        let reserved = ico[base + 3];
        let planes_lo = ico[base + 4];
        let planes_hi = ico[base + 5];
        let _ = (planes_lo, planes_hi);
        let bpp = [ico[base + 6], ico[base + 7]];
        let size = u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]]) as usize;
        let off = u32::from_le_bytes([ico[base + 12], ico[base + 13], ico[base + 14], ico[base + 15]]) as usize;
        headers.push([w, h, colors, reserved, bpp[0], bpp[1]]);
        images.push(ico[off..off + size].to_vec());
    }
    (headers, images)
}

fn build_coff_rsrc_from_ico(ico: &[u8]) -> Vec<u8> {
    let (headers, images) = parse_ico(ico);
    let n_icons = images.len();

    let mut group_data = Vec::with_capacity(6 + n_icons * 14);
    group_data.extend_from_slice(&0u16.to_le_bytes());
    group_data.extend_from_slice(&1u16.to_le_bytes());
    group_data.extend_from_slice(&(n_icons as u16).to_le_bytes());
    for (i, (hdr, img)) in headers.iter().zip(images.iter()).enumerate() {
        group_data.push(hdr[0]); // width
        group_data.push(hdr[1]); // height
        group_data.push(hdr[2]); // colors
        group_data.push(hdr[3]); // reserved
        group_data.extend_from_slice(&1u16.to_le_bytes()); // planes
        group_data.extend_from_slice(&[hdr[4], hdr[5]]); // bit count
        group_data.extend_from_slice(&(img.len() as u32).to_le_bytes());
        group_data.extend_from_slice(&((i + 1) as u16).to_le_bytes());
    }

    let root_off = 0u32;
    let type_icon_dir_off = root_off + 32;
    let type_group_dir_off = type_icon_dir_off + 16 + (n_icons as u32) * 8;
    let lang_dirs_off = type_group_dir_off + 24;
    let data_entries_off = lang_dirs_off + ((n_icons + 1) as u32) * 24;
    let payloads_off = data_entries_off + ((n_icons + 1) as u32) * 16;

    let mut rsrc = Vec::new();
    let mut relocs: Vec<u32> = Vec::with_capacity(n_icons + 1);

    write_dir_header(&mut rsrc, 2);
    write_dir_entry(&mut rsrc, 3, type_icon_dir_off, true);
    write_dir_entry(&mut rsrc, 14, type_group_dir_off, true);

    write_dir_header(&mut rsrc, n_icons as u16);
    for i in 0..n_icons {
        write_dir_entry(&mut rsrc, (i + 1) as u32, lang_dirs_off + (i as u32) * 24, true);
    }

    write_dir_header(&mut rsrc, 1);
    write_dir_entry(&mut rsrc, 1, lang_dirs_off + (n_icons as u32) * 24, true);

    for i in 0..(n_icons + 1) {
        write_dir_header(&mut rsrc, 1);
        write_dir_entry(&mut rsrc, 0x0409, data_entries_off + (i as u32) * 16, false);
    }

    rsrc.resize(payloads_off as usize, 0);

    for (i, img) in images.iter().enumerate() {
        align4(&mut rsrc);
        let p_off = rsrc.len() as u32;
        rsrc.extend_from_slice(img);
        let entry_off = (data_entries_off as usize) + i * 16;
        rsrc[entry_off..entry_off + 4].copy_from_slice(&p_off.to_le_bytes());
        rsrc[entry_off + 4..entry_off + 8].copy_from_slice(&(img.len() as u32).to_le_bytes());
        relocs.push(entry_off as u32);
    }

    align4(&mut rsrc);
    let grp_off = rsrc.len() as u32;
    rsrc.extend_from_slice(&group_data);
    let grp_entry_off = (data_entries_off as usize) + n_icons * 16;
    rsrc[grp_entry_off..grp_entry_off + 4].copy_from_slice(&grp_off.to_le_bytes());
    rsrc[grp_entry_off + 4..grp_entry_off + 8]
        .copy_from_slice(&(group_data.len() as u32).to_le_bytes());
    relocs.push(grp_entry_off as u32);
    align4(&mut rsrc);

    let raw_off = 60u32;
    let reloc_off = raw_off + rsrc.len() as u32;
    let sym_off = reloc_off + (relocs.len() as u32) * 10;

    let mut obj = Vec::with_capacity(sym_off as usize + 22);
    obj.extend_from_slice(&0x8664u16.to_le_bytes());
    obj.extend_from_slice(&1u16.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes());
    obj.extend_from_slice(&sym_off.to_le_bytes());
    obj.extend_from_slice(&1u32.to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes());

    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes());
    obj.extend_from_slice(&(rsrc.len() as u32).to_le_bytes());
    obj.extend_from_slice(&raw_off.to_le_bytes());
    obj.extend_from_slice(&reloc_off.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes());
    obj.extend_from_slice(&(relocs.len() as u16).to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes());
    obj.extend_from_slice(&0x4030_0040u32.to_le_bytes());

    obj.extend_from_slice(&rsrc);

    for rva in relocs {
        obj.extend_from_slice(&rva.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes());
        obj.extend_from_slice(&0x0003u16.to_le_bytes());
    }

    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes());
    obj.extend_from_slice(&1i16.to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes());
    obj.push(3);
    obj.push(0);
    obj.extend_from_slice(&4u32.to_le_bytes());
    obj
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../assets/sudoku.ico");
    println!("cargo:rerun-if-changed=../target/release/sudoku.exe");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("../assets/sudoku.ico");
    let ico_bytes = fs::read(&ico_path).expect("failed to read ../assets/sudoku.ico");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj_path = out_dir.join("installer_res.o");
    fs::write(&obj_path, build_coff_rsrc_from_ico(&ico_bytes))
        .expect("failed to write installer_res.o");

    println!("cargo:rustc-link-arg-bins={}", obj_path.display());
}
