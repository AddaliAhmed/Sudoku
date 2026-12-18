use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy)]
struct Color {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Color {
    const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    fn over(self, dst: Self) -> Self {
        let out_a = self.a + dst.a * (1.0 - self.a);
        if out_a <= 1e-6 {
            return Self::rgba(0, 0, 0, 0);
        }
        Self {
            r: (self.r * self.a + dst.r * dst.a * (1.0 - self.a)) / out_a,
            g: (self.g * self.a + dst.g * dst.a * (1.0 - self.a)) / out_a,
            b: (self.b * self.a + dst.b * dst.a * (1.0 - self.a)) / out_a,
            a: out_a,
        }
    }

    fn to_bgra(self) -> [u8; 4] {
        let clamp_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [
            clamp_u8(self.b),
            clamp_u8(self.g),
            clamp_u8(self.r),
            clamp_u8(self.a),
        ]
    }
}

fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay).max(1e-6)).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn sd_arc(px: f32, py: f32, cx: f32, cy: f32, radius: f32, start_deg: f32, end_deg: f32) -> f32 {
    let dx = px - cx;
    let dy = py - cy;
    let mut ang = dy.atan2(dx).to_degrees();
    while ang < start_deg {
        ang += 360.0;
    }
    if ang <= end_deg {
        return ((dx * dx + dy * dy).sqrt() - radius).abs();
    }
    let s = start_deg.to_radians();
    let e = end_deg.to_radians();
    let d1 = ((px - (cx + radius * s.cos())).powi(2) + (py - (cy + radius * s.sin())).powi(2)).sqrt();
    let d2 = ((px - (cx + radius * e.cos())).powi(2) + (py - (cy + radius * e.sin())).powi(2)).sqrt();
    d1.min(d2)
}

/// Signed distance to a rounded-stroke digit centered in normalized local space [-0.5, 0.5].
fn sd_digit(digit: u8, lx: f32, ly: f32, stroke: f32) -> f32 {
    let d = match digit {
        1 => {
            let s1 = sd_segment(lx, ly, -0.14, -0.22, 0.04, -0.34);
            let s2 = sd_segment(lx, ly, 0.04, -0.34, 0.04, 0.34);
            let s3 = sd_segment(lx, ly, -0.18, 0.34, 0.24, 0.34);
            s1.min(s2).min(s3)
        }
        3 => {
            let top = sd_arc(lx, ly, -0.02, -0.17, 0.17, -145.0, 90.0);
            let bot = sd_arc(lx, ly, -0.02, 0.17, 0.18, -90.0, 145.0);
            top.min(bot)
        }
        4 => {
            let s1 = sd_segment(lx, ly, 0.12, -0.34, -0.24, 0.12);
            let s2 = sd_segment(lx, ly, -0.24, 0.12, 0.26, 0.12);
            let s3 = sd_segment(lx, ly, 0.12, -0.34, 0.12, 0.34);
            s1.min(s2).min(s3)
        }
        5 => {
            let top = sd_segment(lx, ly, -0.20, -0.32, 0.20, -0.32);
            let left = sd_segment(lx, ly, -0.20, -0.32, -0.20, -0.02);
            let mid = sd_segment(lx, ly, -0.20, -0.02, 0.02, -0.04);
            let bowl = sd_arc(lx, ly, 0.00, 0.15, 0.20, -90.0, 155.0);
            top.min(left).min(mid).min(bowl)
        }
        7 => {
            let top = sd_segment(lx, ly, -0.22, -0.32, 0.22, -0.32);
            let diag = sd_segment(lx, ly, 0.22, -0.32, -0.08, 0.34);
            top.min(diag)
        }
        9 => {
            let loop_c = sd_arc(lx, ly, -0.01, -0.13, 0.18, 0.0, 360.0);
            let stem = sd_segment(lx, ly, 0.17, -0.13, 0.15, 0.13);
            let tail = sd_arc(lx, ly, -0.02, 0.15, 0.17, 0.0, 145.0);
            loop_c.min(stem).min(tail)
        }
        _ => 10.0,
    };
    d - stroke
}

fn cov(dist: f32, aa: f32) -> f32 {
    (0.5 - dist / aa).clamp(0.0, 1.0)
}

fn sample_logo(u: f32, v: f32, size: usize) -> Color {
    let aa = 1.1 / size as f32;
    let mut col = Color::rgba(0, 0, 0, 0);

    // Subtle soft drop shadow below outer badge
    let shadow_d = sd_rounded_box(u, v, 0.5, 0.53, 0.43, 0.43, 0.19);
    let shadow_a = (0.5 - shadow_d / 0.08).clamp(0.0, 1.0) * 0.24;
    if shadow_a > 0.0 {
        col = Color::rgba(15, 23, 42, (shadow_a * 255.0) as u8).over(col);
    }

    // Outer royal-blue rounded-square tile with diagonal gradient
    let outer_d = sd_rounded_box(u, v, 0.5, 0.49, 0.44, 0.44, 0.19);
    let outer_a = cov(outer_d, aa);
    if outer_a > 0.0 {
        let grad_t = ((u * 0.45 + v * 0.85) - 0.15).clamp(0.0, 1.0);
        let c_top = Color::rgba(59, 130, 246, 255); // #3B82F6
        let c_bot = Color::rgba(29, 78, 216, 255);  // #1D4ED8
        let mut badge = c_top.lerp(c_bot, grad_t);

        // Subtle inner rim highlight at top edge
        if outer_d > -0.032 {
            let rim = (1.0 - (outer_d + 0.032).abs() / 0.032).clamp(0.0, 1.0);
            let shine = (1.0 - v).clamp(0.0, 1.0);
            badge = badge.lerp(Color::rgba(147, 197, 253, 255), rim * shine * 0.45);
        }
        badge.a = outer_a;
        col = badge.over(col);
    }

    // Inner white Sudoku 3x3 board card
    let grid_hw = 0.325;
    let grid_cx = 0.5;
    let grid_cy = 0.49;
    let board_d = sd_rounded_box(u, v, grid_cx, grid_cy, grid_hw, grid_hw, 0.065);
    let board_a = cov(board_d, aa);
    if board_a > 0.0 {
        let mut card = Color::rgba(203, 213, 225, 255); // #CBD5E1 crisp grid lines
        card.a = board_a;
        col = card.over(col);

        // Render the 9 cells
        let cell_span = (grid_hw * 2.0) / 3.0;
        let gap = if size <= 24 { 0.015 } else { 0.012 };
        let cell_hw = cell_span * 0.5 - gap;
        let board_digits: [[u8; 3]; 3] = [
            [9, 0, 3],
            [1, 5, 0],
            [4, 0, 7],
        ];
        let show_small_digits = size >= 24;

        for r in 0..3 {
            for c in 0..3 {
                let ccx = grid_cx - grid_hw + cell_span * (c as f32 + 0.5);
                let ccy = grid_cy - grid_hw + cell_span * (r as f32 + 0.5);
                let cd = sd_rounded_box(u, v, ccx, ccy, cell_hw, cell_hw, 0.022);
                let ca = cov(cd, aa);
                if ca > 0.0 {
                    let cell_bg = match (r, c) {
                        (1, 1) => Color::rgba(37, 99, 235, 255),   // vibrant center #2563EB
                        (0, 0) => Color::rgba(219, 234, 254, 255), // soft blue #DBEAFE
                        (2, 2) => Color::rgba(209, 250, 229, 255), // soft emerald #D1FAE5
                        _ => Color::rgba(255, 255, 255, 255),
                    };
                    let mut cfill = cell_bg;
                    cfill.a = ca * board_a;
                    col = cfill.over(col);

                    let digit = board_digits[r][c];
                    let draw_digit = digit != 0 && (show_small_digits || (r == 1 && c == 1));
                    if draw_digit {
                        let lx = (u - ccx) / (cell_hw * 1.48);
                        let ly = (v - ccy) / (cell_hw * 1.48);
                        let stroke = if size <= 24 { 0.135 } else { 0.105 };
                        let dd = sd_digit(digit, lx, ly, stroke);
                        let da = cov(dd, aa / (cell_hw * 1.48));
                        if da > 0.0 {
                            let mut fg = match (r, c) {
                                (1, 1) => Color::rgba(255, 255, 255, 255),
                                (0, 0) => Color::rgba(30, 58, 138, 255),
                                (2, 2) => Color::rgba(5, 150, 105, 255),
                                _ => Color::rgba(71, 85, 105, 255),
                            };
                            fg.a = da * ca * board_a;
                            col = fg.over(col);
                        }
                    }
                }
            }
        }
    }

    col
}

/// Renders a size x size bottom-up 32-bpp DIB (BITMAPINFOHEADER + BGRA pixels + AND mask).
fn render_ico_dib(size: usize) -> Vec<u8> {
    let ss = if size <= 64 { 4 } else { 2 };
    let mut pixels = vec![0u8; size * size * 4];

    for y in 0..size {
        for x in 0..size {
            let mut r_acc = 0.0f32;
            let mut g_acc = 0.0f32;
            let mut b_acc = 0.0f32;
            let mut a_acc = 0.0f32;
            for sy in 0..ss {
                for sx in 0..ss {
                    let u = (x as f32 + (sx as f32 + 0.5) / ss as f32) / size as f32;
                    let v = (y as f32 + (sy as f32 + 0.5) / ss as f32) / size as f32;
                    let c = sample_logo(u, v, size);
                    // Premultiplied accumulation for clean alpha edges
                    r_acc += c.r * c.a;
                    g_acc += c.g * c.a;
                    b_acc += c.b * c.a;
                    a_acc += c.a;
                }
            }
            let samples = (ss * ss) as f32;
            let a = a_acc / samples;
            let c = if a > 1e-5 {
                Color {
                    r: (r_acc / samples) / a,
                    g: (g_acc / samples) / a,
                    b: (b_acc / samples) / a,
                    a,
                }
            } else {
                Color::rgba(0, 0, 0, 0)
            };

            // Bottom-up row ordering for BMP DIB
            let dst_y = size - 1 - y;
            let off = (dst_y * size + x) * 4;
            let bgra = c.to_bgra();
            pixels[off..off + 4].copy_from_slice(&bgra);
        }
    }

    let mask_row_bytes = ((size + 31) / 32) * 4;
    let mask_bytes = vec![0u8; mask_row_bytes * size];

    let mut out = Vec::with_capacity(40 + pixels.len() + mask_bytes.len());
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // color + mask heights
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bit count
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((pixels.len() + mask_bytes.len()) as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pixels);
    out.extend_from_slice(&mask_bytes);
    out
}

fn write_ico_file(sizes: &[usize], dibs: &[Vec<u8>]) -> Vec<u8> {
    let count = sizes.len() as u16;
    let mut ico = Vec::new();
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6 + (sizes.len() * 16) as u32;
    for (&sz, dib) in sizes.iter().zip(dibs.iter()) {
        let dim = if sz >= 256 { 0u8 } else { sz as u8 };
        ico.push(dim);
        ico.push(dim);
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bit count
        ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += dib.len() as u32;
    }
    for dib in dibs {
        ico.extend_from_slice(dib);
    }
    ico
}

fn build_group_icon_data(sizes: &[usize], dibs: &[Vec<u8>]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(6 + sizes.len() * 14);
    buf.extend_from_slice(&0u16.to_le_bytes()); // reserved
    buf.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    buf.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    for (i, (&sz, dib)) in sizes.iter().zip(dibs.iter()).enumerate() {
        let dim = if sz >= 256 { 0u8 } else { sz as u8 };
        buf.push(dim);
        buf.push(dim);
        buf.push(0); // color count
        buf.push(0); // reserved
        buf.extend_from_slice(&1u16.to_le_bytes()); // planes
        buf.extend_from_slice(&32u16.to_le_bytes()); // bit count
        buf.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        buf.extend_from_slice(&((i + 1) as u16).to_le_bytes()); // RT_ICON id
    }
    buf
}

fn write_dir_header(buf: &mut Vec<u8>, id_entries: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // timestamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // major
    buf.extend_from_slice(&0u16.to_le_bytes()); // minor
    buf.extend_from_slice(&0u16.to_le_bytes()); // named entries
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

/// Builds a pure-Rust AMD64 COFF object file containing a `.rsrc` section with RT_ICON + RT_GROUP_ICON.
fn build_coff_rsrc_object(sizes: &[usize], dibs: &[Vec<u8>]) -> Vec<u8> {
    let n_icons = sizes.len();
    let group_data = build_group_icon_data(sizes, dibs);

    // Precompute exact section layout offsets
    // Root dir (16 + 2*8 = 32)
    let root_off = 0u32;
    let type_icon_dir_off = root_off + 32; // RT_ICON (3): 16 + n*8
    let type_group_dir_off = type_icon_dir_off + 16 + (n_icons as u32) * 8; // RT_GROUP_ICON (14): 16 + 8
    let lang_dirs_off = type_group_dir_off + 24; // (n + 1) dirs, each 24 bytes
    let data_entries_off = lang_dirs_off + ((n_icons + 1) as u32) * 24; // (n + 1) entries, each 16 bytes
    let payloads_off = data_entries_off + ((n_icons + 1) as u32) * 16;

    let mut rsrc = Vec::new();
    let mut relocs: Vec<u32> = Vec::with_capacity(n_icons + 1);

    // 1. Root directory (sorted ascending: RT_ICON=3, RT_GROUP_ICON=14)
    write_dir_header(&mut rsrc, 2);
    write_dir_entry(&mut rsrc, 3, type_icon_dir_off, true);
    write_dir_entry(&mut rsrc, 14, type_group_dir_off, true);

    // 2. Level-2 dir for RT_ICON (IDs 1..=n_icons)
    assert_eq!(rsrc.len() as u32, type_icon_dir_off);
    write_dir_header(&mut rsrc, n_icons as u16);
    for i in 0..n_icons {
        write_dir_entry(&mut rsrc, (i + 1) as u32, lang_dirs_off + (i as u32) * 24, true);
    }

    // 3. Level-2 dir for RT_GROUP_ICON (ID 1)
    assert_eq!(rsrc.len() as u32, type_group_dir_off);
    write_dir_header(&mut rsrc, 1);
    write_dir_entry(&mut rsrc, 1, lang_dirs_off + (n_icons as u32) * 24, true);

    // 4. Level-3 language directories (en-US = 0x0409)
    assert_eq!(rsrc.len() as u32, lang_dirs_off);
    for i in 0..(n_icons + 1) {
        write_dir_header(&mut rsrc, 1);
        write_dir_entry(&mut rsrc, 0x0409, data_entries_off + (i as u32) * 16, false);
    }

    // 5. Placeholder IMAGE_RESOURCE_DATA_ENTRY slots + record payload relocation offsets
    assert_eq!(rsrc.len() as u32, data_entries_off);
    rsrc.resize((payloads_off) as usize, 0);

    // 6. Write payloads and patch IMAGE_RESOURCE_DATA_ENTRY entries
    for (i, dib) in dibs.iter().enumerate() {
        align4(&mut rsrc);
        let p_off = rsrc.len() as u32;
        rsrc.extend_from_slice(dib);

        let entry_off = (data_entries_off as usize) + i * 16;
        rsrc[entry_off..entry_off + 4].copy_from_slice(&p_off.to_le_bytes());
        rsrc[entry_off + 4..entry_off + 8].copy_from_slice(&(dib.len() as u32).to_le_bytes());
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

    // Assemble COFF object: Header (20) + Section Header (40) + RawData + Relocs + Symbol (18) + StrTab (4)
    let raw_off = 60u32;
    let reloc_off = raw_off + rsrc.len() as u32;
    let sym_off = reloc_off + (relocs.len() as u32) * 10;

    let mut obj = Vec::with_capacity(sym_off as usize + 22);

    // COFF File Header (20 bytes)
    obj.extend_from_slice(&0x8664u16.to_le_bytes()); // IMAGE_FILE_MACHINE_AMD64
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&sym_off.to_le_bytes()); // PointerToSymbolTable
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // Section Header ".rsrc" (40 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&(rsrc.len() as u32).to_le_bytes()); // SizeOfRawData
    obj.extend_from_slice(&raw_off.to_le_bytes()); // PointerToRawData
    obj.extend_from_slice(&reloc_off.to_le_bytes()); // PointerToRelocations
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&(relocs.len() as u16).to_le_bytes()); // NumberOfRelocations
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    obj.extend_from_slice(&0x4030_0040u32.to_le_bytes()); // INITIALIZED_DATA | MEM_READ | ALIGN_4BYTES

    // Section raw bytes
    obj.extend_from_slice(&rsrc);

    // Relocations (IMAGE_REL_AMD64_ADDR32NB = 0x0003)
    for rva in relocs {
        obj.extend_from_slice(&rva.to_le_bytes()); // VirtualAddress
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex (0 = .rsrc)
        obj.extend_from_slice(&0x0003u16.to_le_bytes()); // Type = ADDR32NB
    }

    // Symbol table entry for ".rsrc" (18 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type
    obj.push(3); // IMAGE_SYM_CLASS_STATIC
    obj.push(0); // NumberOfAuxSymbols

    // Empty string table (length = 4)
    obj.extend_from_slice(&4u32.to_le_bytes());

    obj
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let dibs: Vec<Vec<u8>> = sizes.iter().map(|&sz| render_ico_dib(sz)).collect();

    // Save standalone assets/sudoku.ico for convenience
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let _ = fs::create_dir_all(&assets_dir);
    let ico_bytes = write_ico_file(&sizes, &dibs);
    fs::write(assets_dir.join("sudoku.ico"), &ico_bytes).expect("failed to write sudoku.ico");

    // Generate COFF resource object and link it into the binary
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj_path = out_dir.join("sudoku_res.o");
    let obj_bytes = build_coff_rsrc_object(&sizes, &dibs);
    fs::write(&obj_path, &obj_bytes).expect("failed to write sudoku_res.o");

    println!("cargo:rustc-link-arg-bins={}", obj_path.display());
}
