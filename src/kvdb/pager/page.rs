use crate::kvdb::pager::ByteRange;

pub const PAGE_SIZE: usize = 4096;
const HEADER_SIZE: usize = 32;
const CELL_POINTER_SIZE: usize = 8;
const CELL_POINTER_ARRAY_CAPACITY: usize = 64;
const CELL_POINTER_ARRAY_SIZE: usize = CELL_POINTER_ARRAY_CAPACITY * CELL_POINTER_SIZE;
const CELL_AREA_START: usize = HEADER_SIZE + CELL_POINTER_ARRAY_SIZE;
const CELL_AREA_SIZE: usize = PAGE_SIZE - CELL_AREA_START;

#[derive(Debug, PartialEq)]
pub struct Page {
    header: Header,
    ptr_array: CellPtrArray,
    bytes: Vec<u8>,
}

#[derive(PartialEq, Debug)]
pub struct Header {
    // 4 bytes and 28 bytes reserved (zero)
    page_num: u16,   // 2 bytes
    live_count: u16, // 2 bytes
}

#[derive(PartialEq, Debug)]
pub struct CellPtrArray {
    pointers: Vec<CellPtr>,
}

#[derive(PartialEq, Debug, Copy, Clone)]
pub struct CellPtr {
    // 8 bytes
    cell_loc: ByteRange, // 4 bytes
    key_loc: ByteRange,  // 4 bytes
}

impl Page {
    pub fn page_num(&self) -> u16 {
        self.header.page_num
    }

    pub fn ptr_array(&self) -> &CellPtrArray {
        &self.ptr_array
    }

    pub fn bytes(&self) -> &Vec<u8> {
        &self.bytes
    }

    pub fn new(page_num: u16) -> Self {
        Self {
            header: Header::new(page_num),
            ptr_array: CellPtrArray::new(),
            bytes: vec![0u8; CELL_AREA_SIZE],
        }
    }

    pub fn encode(&self) -> [u8; PAGE_SIZE] {
        let mut buf = [0u8; PAGE_SIZE];

        let header_bytes = self.header.encode();
        buf[0..HEADER_SIZE].copy_from_slice(&header_bytes);

        let ptr_array_bytes = self.ptr_array.encode();
        let ptr_array_start = HEADER_SIZE;
        let ptr_array_end = CELL_AREA_START;
        buf[ptr_array_start..ptr_array_end].copy_from_slice(&ptr_array_bytes);

        buf[ptr_array_end..PAGE_SIZE].copy_from_slice(self.bytes.as_slice());
        buf
    }

    pub fn decode(buf: [u8; PAGE_SIZE]) -> Self {
        // header
        let header_bytes = buf[0..HEADER_SIZE].try_into().expect("fixed size");
        let header = Header::decode(header_bytes);

        // pointer array
        let ptr_array_start = HEADER_SIZE;
        let ptr_array_end = CELL_AREA_START;
        let ptr_array_bytes = buf[ptr_array_start..ptr_array_end]
            .try_into()
            .expect("fixed size");
        let ptr_array = CellPtrArray::decode(ptr_array_bytes, header.live_count);

        // cell bytes
        let bytes: Vec<u8> = buf[ptr_array_end..PAGE_SIZE].to_vec();

        Self {
            header,
            ptr_array,
            bytes,
        }
    }

    fn get_key_bytes(&self, cell_ptr: &CellPtr) -> &[u8] {
        let key_loc_start = (cell_ptr.key_loc.offset - CELL_AREA_START as u16) as usize;
        let key_loc_end = key_loc_start + cell_ptr.key_loc.len as usize;
        let key_bytes = &self.bytes[key_loc_start..key_loc_end];
        key_bytes
    }

    pub fn get_cell_bytes(&self, cell_ptr: &CellPtr) -> Vec<u8> {
        let cell_loc_start = (cell_ptr.cell_loc.offset - (CELL_AREA_START) as u16) as usize;
        let cell_loc_end = cell_loc_start + cell_ptr.key_loc.len as usize;
        let cell_bytes = &self.bytes[cell_loc_start..cell_loc_end];
        cell_bytes.to_vec()
    }
    fn binary_search(&self, target: &[u8]) -> Option<CellPtr> {
        let mut low = 0;
        let mut high = self.ptr_array.pointers.len();

        while low < high {
            let mid = (low + (high - low)) / 2;
            let mid_byte = self.get_key_bytes(&self.ptr_array.pointers[mid]);
            if target > mid_byte {
                low = mid + 1;
            } else if target < mid_byte {
                high = mid;
            } else {
                return Some(self.ptr_array.pointers[mid]);
            }
        }
        None
    }
    pub fn lookup_key_cell_pointer(&self, target: &[u8]) -> Option<CellPtr> {
        self.binary_search(target)
    }
}

impl Header {
    fn new(page_num: u16) -> Header {
        Self {
            page_num,
            live_count: 0,
        }
    }
    fn encode(&self) -> [u8; HEADER_SIZE] {
        let mut buf = [0u8; HEADER_SIZE];

        buf[0..2].copy_from_slice(&self.page_num.to_le_bytes());
        buf[2..4].copy_from_slice(&self.live_count.to_le_bytes());
        // buf[4..32] reserved

        buf
    }

    fn decode(buf: &[u8; HEADER_SIZE]) -> Self {
        let page_num = u16::from_le_bytes(buf[0..2].try_into().expect("fixed size"));
        let live_count = u16::from_le_bytes(buf[2..4].try_into().expect("fixed size"));

        Self {
            page_num,
            live_count,
        }
    }
}

impl CellPtrArray {
    fn new() -> Self {
        Self { pointers: vec![] }
    }
    fn encode(&self) -> [u8; CELL_POINTER_ARRAY_SIZE] {
        let mut buf = [0u8; CELL_POINTER_ARRAY_SIZE];

        for (i, cell_ptr) in self.pointers.iter().enumerate() {
            let cell_ptr_bytes = cell_ptr.encode();
            let start = i * CELL_POINTER_SIZE;
            buf[start..start + CELL_POINTER_SIZE].copy_from_slice(&cell_ptr_bytes);
        }

        buf
    }

    fn decode(ptr_array_bytes: [u8; CELL_POINTER_ARRAY_SIZE], live_count: u16) -> Self {
        let mut pointers: Vec<CellPtr> = Vec::new();
        for i in 0..live_count as usize {
            let start = i * CELL_POINTER_SIZE;
            let end = start + CELL_POINTER_SIZE;
            let cell_ptr_bytes = &ptr_array_bytes[start..end];
            let cell_ptr = CellPtr::decode(cell_ptr_bytes.try_into().expect("fixed size"));
            pointers.push(cell_ptr);
        }
        Self { pointers }
    }
}

impl CellPtr {
    fn new(offset: u16, cell_len: u16, key_len: u16) -> Self {
        Self {
            cell_loc: ByteRange {
                offset,
                len: cell_len,
            },
            key_loc: ByteRange {
                offset,
                len: key_len,
            },
        }
    }
    fn encode(&self) -> [u8; CELL_POINTER_SIZE] {
        let mut buf = [0u8; CELL_POINTER_SIZE];

        let cell_loc_bytes = self.cell_loc.encode();
        let key_loc_bytes = self.key_loc.encode();

        buf[0..4].copy_from_slice(&cell_loc_bytes);
        buf[4..8].copy_from_slice(&key_loc_bytes);

        buf
    }
    fn decode(buf: &[u8; CELL_POINTER_SIZE]) -> Self {
        let cell_loc = ByteRange::decode(buf[0..4].try_into().expect("fixed size"));
        let key_loc = ByteRange::decode(buf[4..8].try_into().expect("fixed size"));
        Self { cell_loc, key_loc }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_matches_for_various_pointer_counts() {
        for n in [0, 1, 2, 64] {
            let pointers = ptrs(n, 50, 8);
            let page = page_with(1, pointers);
            assert_eq!(page, round_trip(&page), "n = {n}")
        }
    }

    #[test]
    fn check_header_encoding_size() {
        let header = Header::new(1).encode();
        assert_eq!(header.len(), HEADER_SIZE)
    }

    #[test]
    fn header_reserved_bytes_are_zero() {
        let buf = Header {
            page_num: 7,
            live_count: 3,
        }
        .encode();
        assert!(buf[4..HEADER_SIZE].iter().all(|&b| b == 0));
    }

    #[test]
    fn decode_ignores_slots_past_live_count() {
        let page = page_with(1, ptrs(1, 50, 8));
        let mut buf = page.encode();

        let slot1 = HEADER_SIZE + CELL_POINTER_SIZE; // start of 2nd slot
        buf[slot1..slot1 + CELL_POINTER_SIZE].fill(0xFF); // junk

        let decoded = Page::decode(buf);

        assert_eq!(page, decoded);
        assert_eq!(decoded.ptr_array().pointers.len(), 1);
    }

    // n pointers laid out back to back from CELL_AREA_START, each cell `cell_len` long.
    fn ptrs(n: u16, cell_len: u16, key_len: u16) -> Vec<CellPtr> {
        let mut pointers: Vec<CellPtr> = vec![];

        for i in 0..n {
            let offset = CELL_AREA_START as u16 + (i * cell_len);
            let cell_ptr = CellPtr::new(offset, cell_len, key_len);
            pointers.push(cell_ptr);
        }
        pointers
    }

    // A page with these pointers, live_count set to match, zeroed cell area.
    fn page_with(page_num: u16, pointers: Vec<CellPtr>) -> Page {
        let header = Header {
            page_num,
            live_count: pointers.len() as u16,
        };

        let bytes: Vec<u8> = (0..CELL_AREA_SIZE).map(|i| (i % 251) as u8).collect();
        Page {
            header,
            ptr_array: CellPtrArray { pointers },
            bytes,
        }
    }

    // Encode then decode; returns the decoded page.
    fn round_trip(page: &Page) -> Page {
        Page::decode(page.encode())
    }
}
