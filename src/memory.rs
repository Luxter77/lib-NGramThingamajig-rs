use std::mem::{align_of, size_of, size_of_val};

use crate::tokens::{ChainId, TokenChain, TokenChains, TokenCount, TokenDist, TokenId};
use crate::wordbag::{OrderBag, WordBag};

// Estimates the power-of-two bucket count allocated by hashbrown for a given capacity.
fn hashbrown_buckets(capacity: usize) -> usize {
    if capacity == 0 {
        return 0;
    }
    if capacity < 4 {
        return 4;
    }
    if capacity < 8 {
        return 8;
    }
    let adjusted = capacity.saturating_mul(8) / 7;
    adjusted.next_power_of_two()
}

// Estimates the heap allocation of a hashbrown table storing elements of type T,
// including control bytes and SIMD group padding.
fn hashbrown_table_bytes<T>(capacity: usize) -> usize {
    let buckets = hashbrown_buckets(capacity);
    if buckets == 0 {
        return 0;
    }
    let data_bytes = buckets * size_of::<T>();
    let ctrl_bytes = buckets + 16;
    let align = align_of::<T>().max(16);
    let total = data_bytes + ctrl_bytes;
    (total + align - 1) & !(align - 1)
}

fn heap_size_of_token_dist(dist: &TokenDist) -> usize {
    match dist {
        TokenDist::Empty | TokenDist::Single(_, _) => 0,
        TokenDist::Many(map) => {
            let map_ref = map.as_ref();
            size_of_val(map_ref) + hashbrown_table_bytes::<(TokenId, TokenCount)>(map_ref.capacity())
        }
    }
}

fn heap_size_of_token_chain(chain: &TokenChain) -> usize {
    let table_bytes = hashbrown_table_bytes::<(TokenId, TokenDist)>(chain.capacity());
    let dist_heap_bytes: usize = chain.values().map(heap_size_of_token_dist).sum();
    table_bytes + dist_heap_bytes
}

fn size_of_token_chain(chain: &TokenChain) -> usize {
    size_of_val(chain) + heap_size_of_token_chain(chain)
}

fn size_of_token_chains(chains: &TokenChains) -> usize {
    let base = size_of_val(chains);
    let entries: usize = chains.values().map(|chain| size_of::<ChainId>() + size_of_token_chain(chain)).sum();
    base + entries
}

fn heap_size_of_order_bag(order_bag: &OrderBag) -> usize {
    order_bag.arena_capacity() + order_bag.table_allocation_size()
}

fn size_of_order_bag(order_bag: &OrderBag) -> usize {
    size_of_val(order_bag) + heap_size_of_order_bag(order_bag)
}

fn size_of_wordbag(bag: &WordBag) -> usize {
    let base = size_of_val(bag);
    let orders_vec_bytes = bag.orders_capacity() * size_of::<OrderBag>();
    let order_heap_bytes: usize = bag.orders().iter().map(heap_size_of_order_bag).sum();

    base + orders_vec_bytes + order_heap_bytes
}

pub fn format_bytes(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.2} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn print_bag_size(bag: &WordBag) -> usize {
    let bag_size: usize = size_of_wordbag(&bag);
    println!("\nPER-ORDER BAG MEMORY USAGE:");
    let mut orders: Vec<&OrderBag> = bag.orders().iter().collect();
    orders.sort_by_key(|ob| ob.order());
    for order_bag in orders {
        let order_size = size_of_order_bag(order_bag);
        println!("Order({:>3}): {:>10} tokens, {:>12} bytes ({})", order_bag.order(), order_bag.len(), order_size, format_bytes(order_size));
    }
    println!("\nBAG MEMORY USAGE:");
    println!("WordBag: {:>12} bytes ({})\n", bag_size, format_bytes(bag_size));

    return bag_size;
}

pub fn print_chain_size(chains: &TokenChains) -> usize {
    let chains_size: usize = size_of_token_chains(chains);

    println!("\nCHAIN MEMORY USAGE:");
    println!("\tTokenChains: {:>12} bytes ({})\n", chains_size, format_bytes(chains_size));
    println!("PER-CHAIN MEMORY USAGE:");
    for (chain_id, chain) in chains {
        let chain_size = size_of_token_chain(chain);
        println!("\tChain({:>3}): {:>10} keys, {:>12} bytes ({})", chain_id.0, chain.len(), chain_size, format_bytes(chain_size));
    }
    return chains_size;
}
