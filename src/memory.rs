// use std::mem::{align_of, size_of, size_of_val};

// use crate::tokens::{ChainId, TokenChain, TokenChains, TokenCount, TokenDist, TokenId, TokenValue};
// use crate::wordbag::WordBag;

// // Estimates the power-of-two bucket count allocated by hashbrown for a given capacity.
// fn hashbrown_buckets(capacity: usize) -> usize {
//     if capacity == 0 {
//         return 0;
//     }
//     if capacity < 4 {
//         return 4;
//     }
//     if capacity < 8 {
//         return 8;
//     }
//     let adjusted = capacity.saturating_mul(8) / 7;
//     adjusted.next_power_of_two()
// }

// // Estimates the heap allocation of a hashbrown table storing elements of type T,
// // including control bytes and SIMD group padding.
// fn hashbrown_table_bytes<T>(capacity: usize) -> usize {
//     let buckets = hashbrown_buckets(capacity);
//     if buckets == 0 {
//         return 0;
//     }
//     let data_bytes = buckets * size_of::<T>();
//     let ctrl_bytes = buckets + 16;
//     let align = align_of::<T>().max(16);
//     let total = data_bytes + ctrl_bytes;
//     (total + align - 1) & !(align - 1)
// }

// pub fn heap_size_of_token_dist(dist: &TokenDist) -> usize {
//     match dist {
//         TokenDist::Empty | TokenDist::Single(_, _) => 0,
//         TokenDist::Many(map) => {
//             let map_ref = map.as_ref();
//             size_of_val(map_ref) + hashbrown_table_bytes::<(TokenId, TokenCount)>(map_ref.capacity())
//         }
//     }
// }

// pub fn heap_size_of_token_chain(chain: &TokenChain) -> usize {
//     let table_bytes = hashbrown_table_bytes::<(TokenId, TokenDist)>(chain.capacity());
//     let dist_heap_bytes: usize = chain.values().map(heap_size_of_token_dist).sum();
//     table_bytes + dist_heap_bytes
// }

// pub fn size_of_token_chain(chain: &TokenChain) -> usize {
//     size_of_val(chain) + heap_size_of_token_chain(chain)
// }

// pub fn size_of_token_chains(chains: &TokenChains) -> usize {
//     let base = size_of_val(chains);
//     let entries: usize = chains.values().map(|chain| size_of::<ChainId>() + size_of_token_chain(chain)).sum();
//     base + entries
// }

// pub fn size_of_wordbag<S: std::hash::BuildHasher>(bag: &WordBag<S>) -> usize {
//     let base = size_of_val(bag);
//     let cap = bag.tokens_capacity();

//     // IndexSet stores a Vec of (HashValue, TokenValue) entries plus a hashbrown index table.
//     let entries_vec_bytes = cap * (size_of::<usize>() + size_of::<TokenValue>());
//     let index_table_bytes = hashbrown_table_bytes::<usize>(cap);

//     let token_heap_bytes: usize = bag
//         .tokens_iter()
//         .map(|tv| match tv {
//             TokenValue::Normal(bytes) => bytes.capacity(),
//             _ => 0,
//         })
//         .sum();

//     base + entries_vec_bytes + index_table_bytes + token_heap_bytes
// }

// pub fn format_bytes(bytes: usize) -> String {
//     const KB: f64 = 1024.0;
//     const MB: f64 = KB * 1024.0;
//     const GB: f64 = MB * 1024.0;

//     let b = bytes as f64;
//     if b >= GB {
//         format!("{:.2} GB", b / GB)
//     } else if b >= MB {
//         format!("{:.2} MB", b / MB)
//     } else if b >= KB {
//         format!("{:.2} KB", b / KB)
//     } else {
//         format!("{} B", bytes)
//     }
// }
