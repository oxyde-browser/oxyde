//! Lecture des polices compressées WOFF et WOFF2 : chaque fichier est remis
//! sous la forme TrueType ou OpenType (« sfnt ») que lit le reste du texte.
//!
//! WOFF 1.0 range chaque table à part, compressée ou non par zlib. WOFF 2.0
//! compresse toutes les tables d'un bloc par Brotli et, le plus souvent,
//! réécrit `glyf`, `loca` et parfois `hmtx` sous une forme plus compacte
//! qu'il faut reconstruire.
//!
//! LIMITES CONNUES : les collections WOFF2 (`ttcf`) ne sont pas lues ; les
//! métadonnées et les données privées sont ignorées ; les sommes de
//! contrôle des tables ne sont pas vérifiées.

use std::io::Read;

/// Taille maximale d'une police décompressée.
const MAX_SIZE: usize = 64 << 20;

/// Vrai si `data` porte la signature d'un fichier WOFF ou WOFF2.
#[must_use]
pub fn is_woff(data: &[u8]) -> bool {
    matches!(data.get(..4), Some(b"wOFF" | b"wOF2"))
}

/// Remet un fichier WOFF ou WOFF2 sous forme sfnt. `None` si le fichier
/// n'est pas d'un de ces formats ou s'il est mal formé.
#[must_use]
pub fn decode(data: &[u8]) -> Option<Vec<u8>> {
    match data.get(..4)? {
        b"wOFF" => decode_woff1(data),
        b"wOF2" => decode_woff2(data),
        _ => None,
    }
}

/// Lecteur d'octets grand-boutistes, qui échoue au lieu de déborder.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.data.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let b = self.bytes(2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Option<i16> {
        let b = self.bytes(2)?;
        Some(i16::from_be_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.bytes(4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn size(&mut self) -> Option<usize> {
        usize::try_from(self.u32()?).ok()
    }

    /// Entier `255UInt16` de WOFF2 : un à trois octets.
    fn u16_255(&mut self) -> Option<u16> {
        match self.u8()? {
            253 => self.u16(),
            254 => Some(u16::from(self.u8()?) + 506),
            255 => Some(u16::from(self.u8()?) + 253),
            code => Some(u16::from(code)),
        }
    }

    /// Entier `UIntBase128` de WOFF2 : sept bits par octet, cinq octets au
    /// plus, sans zéro de tête.
    fn base128(&mut self) -> Option<u32> {
        let mut value: u32 = 0;
        for index in 0..5 {
            let byte = self.u8()?;
            if index == 0 && byte == 0x80 {
                return None;
            }
            if value & 0xfe00_0000 != 0 {
                return None;
            }
            value = (value << 7) | u32::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
}

/// Assemble un fichier sfnt de saveur `flavor` à partir de `tables`.
fn build_sfnt(flavor: u32, mut tables: Vec<([u8; 4], Vec<u8>)>) -> Option<Vec<u8>> {
    tables.sort_by_key(|(tag, _)| *tag);
    let count = u16::try_from(tables.len()).ok().filter(|n| *n > 0)?;
    // Plus grande puissance de deux qui tient dans le nombre de tables.
    let entry_selector = 15 - count.leading_zeros() as u16;
    let search_range = (1u16 << entry_selector).checked_mul(16)?;
    let mut out = Vec::new();
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&(count * 16 - search_range).to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        let checksum = data.chunks(4).fold(0u32, |sum, chunk| {
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            sum.wrapping_add(u32::from_be_bytes(word))
        });
        out.extend_from_slice(tag);
        out.extend_from_slice(&checksum.to_be_bytes());
        out.extend_from_slice(&u32::try_from(offset).ok()?.to_be_bytes());
        out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}

/// Lit au plus `limit` octets de `source` ; `None` si elle en donne plus ou
/// si elle échoue.
fn read_limited(source: impl Read, limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    source.take(limit as u64 + 1).read_to_end(&mut out).ok()?;
    (out.len() <= limit).then_some(out)
}

fn decode_woff1(data: &[u8]) -> Option<Vec<u8>> {
    let mut header = Reader::new(data);
    header.bytes(4)?;
    let flavor = header.u32()?;
    header.u32()?;
    let count = usize::from(header.u16()?);
    // Réservé, taille sfnt, version, métadonnées et données privées.
    header.bytes(2 + 4 + 4 + 12 + 8)?;
    let mut tables = Vec::with_capacity(count);
    let mut total = 0usize;
    for _ in 0..count {
        let tag: [u8; 4] = header.bytes(4)?.try_into().ok()?;
        let offset = header.size()?;
        let compressed = header.size()?;
        let original = header.size()?;
        header.u32()?;
        total = total.checked_add(original)?;
        if total > MAX_SIZE || compressed > original {
            return None;
        }
        let stored = data.get(offset..offset.checked_add(compressed)?)?;
        let table = if compressed == original {
            stored.to_vec()
        } else {
            read_limited(flate2::read::ZlibDecoder::new(stored), original)?
        };
        if table.len() != original {
            return None;
        }
        tables.push((tag, table));
    }
    build_sfnt(flavor, tables)
}

/// Étiquettes des tables connues de WOFF2, dans l'ordre de leur numéro.
const KNOWN_TAGS: [&[u8; 4]; 63] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm",
    b"glyf", b"loca", b"prep", b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern",
    b"LTSH", b"PCLT", b"VDMX", b"vhea", b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC",
    b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"SVG ", b"sbix", b"acnt", b"avar",
    b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar", b"gvar", b"hsty",
    b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat",
    b"Gloc", b"Feat", b"Sill",
];

/// Entrée du répertoire WOFF2.
struct Entry {
    tag: [u8; 4],
    /// Vrai si la table est réécrite (`glyf`, `loca`, `hmtx`).
    transformed: bool,
    original: usize,
    /// Longueur dans le flux décompressé.
    stored: usize,
}

fn decode_woff2(data: &[u8]) -> Option<Vec<u8>> {
    let mut header = Reader::new(data);
    header.bytes(4)?;
    let flavor = header.u32()?;
    if &flavor.to_be_bytes() == b"ttcf" {
        return None;
    }
    header.u32()?;
    let count = usize::from(header.u16()?);
    header.bytes(2 + 4)?;
    let compressed = header.size()?;
    // Version, métadonnées et données privées.
    header.bytes(4 + 12 + 8)?;

    let mut entries = Vec::with_capacity(count);
    let mut total = 0usize;
    for _ in 0..count {
        let flags = header.u8()?;
        let tag: [u8; 4] = match flags & 0x3f {
            63 => header.bytes(4)?.try_into().ok()?,
            index => *KNOWN_TAGS[usize::from(index)],
        };
        let version = flags >> 6;
        // `glyf` et `loca` sont réécrites à la version 0, les autres tables
        // à toute version non nulle.
        let transformed = if &tag == b"glyf" || &tag == b"loca" {
            version == 0
        } else {
            version != 0
        };
        let original = usize::try_from(header.base128()?).ok()?;
        let stored = if transformed {
            usize::try_from(header.base128()?).ok()?
        } else {
            original
        };
        total = total.checked_add(stored)?;
        if total > MAX_SIZE || original > MAX_SIZE {
            return None;
        }
        entries.push(Entry {
            tag,
            transformed,
            original,
            stored,
        });
    }
    let stream = data.get(header.at..header.at.checked_add(compressed)?)?;
    let plain = read_limited(brotli_decompressor::Decompressor::new(stream, 4096), total)?;
    if plain.len() != total {
        return None;
    }

    // Découpe du flux, dans l'ordre du répertoire.
    let mut at = 0;
    let mut stored: Vec<&[u8]> = Vec::with_capacity(count);
    for entry in &entries {
        stored.push(&plain[at..at + entry.stored]);
        at += entry.stored;
    }
    let find = |tag: &[u8; 4]| entries.iter().position(|entry| &entry.tag == tag);

    // `glyf` et `loca` se reconstruisent ensemble.
    let mut glyphs = None;
    if let Some(index) = find(b"glyf").filter(|index| entries[*index].transformed) {
        let loca = find(b"loca")?;
        if !entries[loca].transformed || entries[loca].stored != 0 {
            return None;
        }
        glyphs = Some(rebuild_glyf(stored[index])?);
    }

    let mut tables = Vec::with_capacity(count);
    for (index, entry) in entries.iter().enumerate() {
        let table = match (&entry.tag, entry.transformed, &glyphs) {
            (b"glyf", true, Some(rebuilt)) => rebuilt.glyf.clone(),
            (b"loca", true, Some(rebuilt)) => rebuilt.loca.clone(),
            (b"hmtx", true, _) => {
                let hhea = stored[find(b"hhea")?];
                let metrics = usize::from(Reader::new(hhea.get(34..)?).u16()?);
                rebuild_hmtx(stored[index], metrics, glyphs.as_ref()?)?
            }
            (_, false, _) => stored[index].to_vec(),
            _ => return None,
        };
        if !entry.transformed && table.len() != entry.original {
            return None;
        }
        tables.push((entry.tag, table));
    }
    // `head` dit la forme de `loca` : celle qui vient d'être écrite.
    if let Some(rebuilt) = &glyphs {
        let head = tables.iter_mut().find(|(tag, _)| tag == b"head")?;
        let format = head.1.get_mut(50..52)?;
        format.copy_from_slice(&rebuilt.index_format.to_be_bytes());
    }
    build_sfnt(flavor, tables)
}

/// Tables `glyf` et `loca` reconstruites.
struct Glyphs {
    glyf: Vec<u8>,
    loca: Vec<u8>,
    index_format: u16,
    /// `xMin` de chaque glyphe, pour `hmtx`.
    x_mins: Vec<i16>,
}

const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME_OR_POSITIVE: u8 = 0x10;
const Y_SAME_OR_POSITIVE: u8 = 0x20;
const OVERLAP_SIMPLE: u8 = 0x40;

fn push_i16(out: &mut Vec<u8>, value: i16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

/// Reconstruit `glyf` et `loca` depuis la table `glyf` réécrite de WOFF2.
fn rebuild_glyf(data: &[u8]) -> Option<Glyphs> {
    let mut header = Reader::new(data);
    header.u16()?;
    let options = header.u16()?;
    let glyph_count = usize::from(header.u16()?);
    let index_format = header.u16()?;
    let mut sizes = [0usize; 7];
    for size in &mut sizes {
        *size = header.size()?;
    }
    let mut next = header.at;
    let mut stream = |size: usize| -> Option<Reader<'_>> {
        let slice = data.get(next..next.checked_add(size)?)?;
        next += size;
        Some(Reader::new(slice))
    };
    let mut contours = stream(sizes[0])?;
    let mut points = stream(sizes[1])?;
    let mut flags = stream(sizes[2])?;
    let mut glyph = stream(sizes[3])?;
    let mut composite = stream(sizes[4])?;
    let mut boxes = stream(sizes[5])?;
    let mut instructions = stream(sizes[6])?;
    let bitmap_size = glyph_count.div_ceil(32) * 4;
    let box_bitmap = boxes.bytes(bitmap_size)?;
    let overlap_bitmap = if options & 1 != 0 {
        Some(data.get(next..next.checked_add(glyph_count.div_ceil(8))?)?)
    } else {
        None
    };
    let bit = |bitmap: &[u8], index: usize| bitmap[index / 8] & (0x80 >> (index % 8)) != 0;

    let mut glyf = Vec::new();
    let mut offsets = Vec::with_capacity(glyph_count + 1);
    let mut x_mins = Vec::with_capacity(glyph_count);
    for index in 0..glyph_count {
        offsets.push(glyf.len());
        let explicit_box = bit(box_bitmap, index);
        let contour_count = contours.i16()?;
        let mut x_min = 0;
        match contour_count {
            0 => {
                if explicit_box {
                    return None;
                }
            }
            -1 => {
                // Glyphe composé : sa boîte est toujours écrite.
                if !explicit_box {
                    return None;
                }
                push_i16(&mut glyf, -1);
                let bounds = boxes.bytes(8)?;
                x_min = i16::from_be_bytes([bounds[0], bounds[1]]);
                glyf.extend_from_slice(bounds);
                let mut with_instructions = false;
                loop {
                    let component = composite.u16()?;
                    let mut size = 2 + if component & 0x0001 != 0 { 4 } else { 2 };
                    if component & 0x0008 != 0 {
                        size += 2;
                    } else if component & 0x0040 != 0 {
                        size += 4;
                    } else if component & 0x0080 != 0 {
                        size += 8;
                    }
                    with_instructions |= component & 0x0100 != 0;
                    push_u16(&mut glyf, component);
                    glyf.extend_from_slice(composite.bytes(size)?);
                    if component & 0x0020 == 0 {
                        break;
                    }
                }
                if with_instructions {
                    let length = glyph.u16_255()?;
                    push_u16(&mut glyf, length);
                    glyf.extend_from_slice(instructions.bytes(usize::from(length))?);
                }
            }
            count if count > 0 => {
                let mut ends = Vec::with_capacity(usize::try_from(count).ok()?);
                let mut point_count = 0usize;
                for _ in 0..count {
                    point_count += usize::from(points.u16_255()?);
                    ends.push(u16::try_from(point_count.checked_sub(1)?).ok()?);
                }
                // Points en coordonnées absolues.
                let mut outline = Vec::with_capacity(point_count);
                let (mut x, mut y) = (0i32, 0i32);
                for _ in 0..point_count {
                    let flag = flags.u8()?;
                    let (dx, dy) = triplet(flag & 0x7f, &mut glyph)?;
                    x = x.checked_add(dx)?;
                    y = y.checked_add(dy)?;
                    outline.push((x, y, flag & 0x80 == 0));
                }
                let instruction_count = glyph.u16_255()?;
                push_i16(&mut glyf, count);
                if explicit_box {
                    let bounds = boxes.bytes(8)?;
                    x_min = i16::from_be_bytes([bounds[0], bounds[1]]);
                    glyf.extend_from_slice(bounds);
                } else {
                    let bound = |pick: fn(&(i32, i32, bool)) -> i32, max: bool| -> Option<i16> {
                        let values = outline.iter().map(pick);
                        let value = if max { values.max() } else { values.min() };
                        i16::try_from(value.unwrap_or(0)).ok()
                    };
                    x_min = bound(|p| p.0, false)?;
                    push_i16(&mut glyf, x_min);
                    push_i16(&mut glyf, bound(|p| p.1, false)?);
                    push_i16(&mut glyf, bound(|p| p.0, true)?);
                    push_i16(&mut glyf, bound(|p| p.1, true)?);
                }
                for end in ends {
                    push_u16(&mut glyf, end);
                }
                push_u16(&mut glyf, instruction_count);
                glyf.extend_from_slice(instructions.bytes(usize::from(instruction_count))?);
                let overlap = overlap_bitmap.is_some_and(|bitmap| bit(bitmap, index));
                write_points(&mut glyf, &outline, overlap)?;
            }
            _ => return None,
        }
        x_mins.push(x_min);
        glyf.resize(glyf.len().next_multiple_of(4), 0);
    }
    offsets.push(glyf.len());

    let mut loca = Vec::new();
    for offset in offsets {
        if index_format == 0 {
            push_u16(&mut loca, u16::try_from(offset / 2).ok()?);
        } else {
            loca.extend_from_slice(&u32::try_from(offset).ok()?.to_be_bytes());
        }
    }
    Some(Glyphs {
        glyf,
        loca,
        index_format,
        x_mins,
    })
}

/// Déplacement d'un point, codé sur un à quatre octets selon `flag` (les
/// sept bits bas de son drapeau).
fn triplet(flag: u8, stream: &mut Reader<'_>) -> Option<(i32, i32)> {
    let sign = |bit: u8, value: i32| if bit & 1 != 0 { value } else { -value };
    let flag_bits = i32::from(flag);
    Some(if flag < 10 {
        let b = i32::from(stream.u8()?);
        (0, sign(flag, ((flag_bits & 14) << 7) + b))
    } else if flag < 20 {
        let b = i32::from(stream.u8()?);
        (sign(flag, (((flag_bits - 10) & 14) << 7) + b), 0)
    } else if flag < 84 {
        let b0 = flag_bits - 20;
        let b1 = i32::from(stream.u8()?);
        (
            sign(flag, 1 + (b0 & 0x30) + (b1 >> 4)),
            sign(flag >> 1, 1 + ((b0 & 0x0c) << 2) + (b1 & 0x0f)),
        )
    } else if flag < 120 {
        let b0 = flag_bits - 84;
        let b = stream.bytes(2)?;
        (
            sign(flag, 1 + ((b0 / 12) << 8) + i32::from(b[0])),
            sign(flag >> 1, 1 + (((b0 % 12) >> 2) << 8) + i32::from(b[1])),
        )
    } else if flag < 124 {
        let b = stream.bytes(3)?;
        (
            sign(flag, (i32::from(b[0]) << 4) + (i32::from(b[1]) >> 4)),
            sign(flag >> 1, ((i32::from(b[1]) & 0x0f) << 8) + i32::from(b[2])),
        )
    } else {
        let b = stream.bytes(4)?;
        (
            sign(flag, (i32::from(b[0]) << 8) + i32::from(b[1])),
            sign(flag >> 1, (i32::from(b[2]) << 8) + i32::from(b[3])),
        )
    })
}

/// Écrit les drapeaux puis les coordonnées d'un glyphe simple, sous la
/// forme compacte de `glyf`.
fn write_points(out: &mut Vec<u8>, outline: &[(i32, i32, bool)], overlap: bool) -> Option<()> {
    let mut flags: Vec<u8> = Vec::with_capacity(outline.len());
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    let (mut last_x, mut last_y) = (0i32, 0i32);
    for (index, (x, y, on_curve)) in outline.iter().enumerate() {
        let mut flag = if *on_curve { ON_CURVE } else { 0 };
        if overlap && index == 0 {
            flag |= OVERLAP_SIMPLE;
        }
        let mut axis = |delta: i32, short: u8, same: u8, bytes: &mut Vec<u8>| -> Option<()> {
            if delta == 0 {
                flag |= same;
            } else if (-255..=255).contains(&delta) {
                flag |= short | if delta > 0 { same } else { 0 };
                bytes.push(u8::try_from(delta.abs()).ok()?);
            } else {
                bytes.extend_from_slice(&i16::try_from(delta).ok()?.to_be_bytes());
            }
            Some(())
        };
        axis(x - last_x, X_SHORT, X_SAME_OR_POSITIVE, &mut xs)?;
        axis(y - last_y, Y_SHORT, Y_SAME_OR_POSITIVE, &mut ys)?;
        (last_x, last_y) = (*x, *y);
        flags.push(flag);
    }
    // Les drapeaux égaux qui se suivent sont écrits une fois, avec un compte.
    let mut index = 0;
    while index < flags.len() {
        let flag = flags[index];
        let run = flags[index..]
            .iter()
            .take(256)
            .take_while(|other| **other == flag)
            .count();
        if run > 1 {
            out.push(flag | REPEAT);
            out.push(u8::try_from(run - 1).ok()?);
        } else {
            out.push(flag);
        }
        index += run;
    }
    out.extend_from_slice(&xs);
    out.extend_from_slice(&ys);
    Some(())
}

/// Reconstruit `hmtx` depuis sa forme réécrite : les approches gauches
/// omises valent le `xMin` du glyphe.
fn rebuild_hmtx(data: &[u8], metrics: usize, glyphs: &Glyphs) -> Option<Vec<u8>> {
    let glyph_count = glyphs.x_mins.len();
    if metrics == 0 || metrics > glyph_count {
        return None;
    }
    let mut stream = Reader::new(data);
    let flags = stream.u8()?;
    let advances: Vec<u16> = (0..metrics).map(|_| stream.u16()).collect::<Option<_>>()?;
    let mut bearings = Vec::with_capacity(glyph_count);
    for (index, x_min) in glyphs.x_mins.iter().enumerate() {
        let omitted = if index < metrics {
            flags & 1 != 0
        } else {
            flags & 2 != 0
        };
        bearings.push(if omitted { *x_min } else { stream.i16()? });
    }
    let mut out = Vec::with_capacity(2 * (glyph_count + metrics));
    for (index, bearing) in bearings.into_iter().enumerate() {
        if let Some(advance) = advances.get(index) {
            push_u16(&mut out, *advance);
        }
        push_i16(&mut out, bearing);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Police d'essai de quatre glyphes : vide, carré, triangle, et un
    /// glyphe composé des deux. La même, en WOFF et en WOFF2.
    const WOFF: &[u8] = include_bytes!("essais/essai.woff");
    const WOFF2: &[u8] = include_bytes!("essais/essai.woff2");

    /// Table `tag` d'un fichier sfnt.
    fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> &'a [u8] {
        let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
        (0..count)
            .map(|index| &font[12 + 16 * index..28 + 16 * index])
            .find(|entry| &entry[..4] == tag)
            .map(|entry| {
                let word = |at: usize| {
                    u32::from_be_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]])
                        as usize
                };
                &font[word(8)..word(8) + word(12)]
            })
            .expect("table présente")
    }

    #[test]
    fn woff_and_woff2_give_the_same_font() {
        let first = decode(WOFF).expect("WOFF lu");
        let second = decode(WOFF2).expect("WOFF2 lu");
        assert_eq!(&first[..4], [0, 1, 0, 0]);
        assert_eq!(&second[..4], [0, 1, 0, 0]);
        // Les tables recopiées sont les mêmes à l'octet près.
        for tag in [b"cmap", b"hhea", b"maxp", b"name", b"OS/2", b"post"] {
            assert_eq!(table(&first, tag), table(&second, tag), "{tag:?}");
        }
        // `hmtx`, réécrite par WOFF2, retrouve avances et approches.
        assert_eq!(table(&first, b"hmtx"), table(&second, b"hmtx"));
        assert_eq!(
            table(&second, b"hmtx"),
            [1, 244, 0, 0, 3, 32, 0, 100, 3, 32, 0, 50, 5, 220, 0, 100]
        );
    }

    #[test]
    fn woff2_glyphs_are_rebuilt() {
        let font = decode(WOFF2).expect("WOFF2 lu");
        let (glyf, loca) = (table(&font, b"glyf"), table(&font, b"loca"));
        // `loca` court : cinq décalages, en moitiés d'octets.
        assert_eq!(loca.len(), 10);
        let offset = |index: usize| {
            2 * usize::from(u16::from_be_bytes([loca[2 * index], loca[2 * index + 1]]))
        };
        assert_eq!(offset(0), offset(1), "glyphe vide");
        // Le carré : un contour, boîte de (100, 0) à (700, 600), quatre points.
        let square = &glyf[offset(1)..offset(2)];
        assert_eq!(
            &square[..14],
            [0, 1, 0, 100, 0, 0, 2, 188, 2, 88, 0, 3, 0, 0]
        );
        // Le glyphe composé garde ses deux composants.
        let double = &glyf[offset(3)..offset(4)];
        assert_eq!(&double[..2], [0xff, 0xff]);
        assert_eq!(&double[12..14], [0, 1], "premier composant : le carré");
    }

    #[test]
    fn damaged_files_are_refused() {
        assert!(decode(b"wOFF").is_none());
        assert!(decode(b"wOF2\0\x01\0\0").is_none());
        assert!(decode(&WOFF2[..WOFF2.len() - 20]).is_none());
        assert!(decode(&WOFF[..WOFF.len() / 2]).is_none());
        let mut garbled = WOFF2.to_vec();
        for byte in garbled.iter_mut().skip(60) {
            *byte = byte.wrapping_mul(31).wrapping_add(7);
        }
        assert!(decode(&garbled).is_none());
        assert!(
            decode(&[0, 1, 0, 0, 0, 0]).is_none(),
            "déjà une police sfnt"
        );
    }
}
