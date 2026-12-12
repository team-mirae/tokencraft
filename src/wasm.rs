//! The toolchain as a WebAssembly module, for a web page. Three exports, and no imports: the
//! page gives a command line, its files and its standard input in one block of memory, and reads
//! the exit status, what was printed and what was written from another.
//!
//! A block is a sequence of fields. A text or bytes field is its length as 4 bytes, little
//! endian, then the bytes; a list is its count as 4 bytes, then its items.
//!   request:  the arguments (a list of text), the files (a list of name and bytes), standard input
//!   response: the exit status (4 bytes), standard output, standard error, files written (a list
//!             of name and bytes)
//! `tc_command` returns the address of 4 bytes holding the response's length, then the response.

use crate::cli::{command, Host};

#[no_mangle]
pub extern "C" fn tc_alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Frees a block from `tc_alloc`, or a response: `n` is the size asked for, or the response's
/// length plus the 4 bytes in front of it.
///
/// # Safety
/// `p` and `n` must be exactly what `tc_alloc` or `tc_command` gave.
#[no_mangle]
pub unsafe extern "C" fn tc_free(p: *mut u8, n: usize) {
    drop(Vec::from_raw_parts(p, 0, n.max(1)));
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn count(&mut self) -> usize {
        let (head, rest) = self.0.split_at(4);
        self.0 = rest;
        u32::from_le_bytes(head.try_into().unwrap()) as usize
    }
    fn bytes(&mut self) -> Vec<u8> {
        let n = self.count();
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        head.to_vec()
    }
    fn text(&mut self) -> String {
        String::from_utf8_lossy(&self.bytes()).into_owned()
    }
}

fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

/// Runs one command. See the top of this file for the two blocks.
///
/// # Safety
/// `p` must be the address of `n` bytes holding a well-formed request.
#[no_mangle]
pub unsafe extern "C" fn tc_command(p: *const u8, n: usize) -> *mut u8 {
    let mut r = Reader(std::slice::from_raw_parts(p, n));
    let args: Vec<String> = (0..r.count()).map(|_| r.text()).collect();
    let files = (0..r.count()).map(|_| (r.text(), r.bytes())).collect();
    let stdin = r.bytes();
    let mut host = Host { files: Some(files), stdin: Some(stdin), ..Host::default() };
    let status = command(&args, &mut host);
    let mut out = vec![0u8; 4];
    out.extend_from_slice(&status.to_le_bytes());
    put(&mut out, &host.out);
    put(&mut out, &host.err);
    out.extend_from_slice(&(host.written.len() as u32).to_le_bytes());
    for (name, bytes) in &host.written {
        put(&mut out, name.as_bytes());
        put(&mut out, bytes);
    }
    let len = (out.len() - 4) as u32;
    out[..4].copy_from_slice(&len.to_le_bytes());
    out.shrink_to_fit();
    let ptr = out.as_mut_ptr();
    std::mem::forget(out);
    ptr
}
