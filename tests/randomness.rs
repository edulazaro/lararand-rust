mod common;

use std::collections::{BTreeMap, BTreeSet};

use lararand::sources::SystemSource;
use lararand::{Error, Randomness};

use common::SequenceSource;

fn scripted(values: impl IntoIterator<Item = u8>) -> Randomness {
    Randomness::new(SequenceSource::new(values))
}

fn real() -> Randomness {
    Randomness::new(SystemSource)
}

fn is_invalid<T: std::fmt::Debug>(result: lararand::Result<T>) -> bool {
    matches!(result, Err(Error::InvalidArgument(_)))
}

/// The whole reason `below()` exists, proved rather than asserted.
///
/// A byte holds 256 values and a deck holds 78. 256 is not a multiple of 78, so the obvious
/// `byte % 78` deals residues 0-21 four times per 256 bytes and residues 22-77 three times: the
/// first 22 cards of the deck would come up 33% more often than the rest, forever, with nothing
/// ever failing. Feeding every byte value in order and counting what comes out shows the fix
/// works: the 22 values that would have skewed it are discarded, and each of the 78 outcomes
/// appears exactly three times.
#[tokio::test]
async fn it_deals_a_range_evenly_from_bytes_that_do_not_divide_into_it() {
    let rand = scripted(0..=255);
    let mut counts = [0u32; 78];

    // 234 is how many of the 256 survive: the largest multiple of 78 that fits.
    for _ in 0..234 {
        counts[rand.below(78).await.unwrap() as usize] += 1;
    }

    assert_eq!(counts, [3; 78]);

    let mut naive = [0u32; 78];

    for byte in 0..=255usize {
        naive[byte % 78] += 1;
    }

    assert_eq!(naive[0], 4);
    assert_eq!(naive[77], 3);
}

/// The same proof at the edges of one byte: 255, 256 and 257 outcomes, where the width changes.
#[tokio::test]
async fn every_outcome_is_equally_likely_at_the_edges_of_a_byte() {
    // 255 outcomes: the 256th byte value is the one thrown away.
    let rand = scripted(0..=255);
    let mut counts = BTreeMap::new();

    for _ in 0..255 {
        *counts.entry(rand.below(255).await.unwrap()).or_insert(0) += 1;
    }

    assert_eq!(counts.len(), 255);
    assert!(counts.values().all(|count| *count == 1));

    // 256 outcomes take two bytes, and every pair appears once: each outcome exactly 256 times.
    let pairs = (0..=65_535u32).flat_map(|value| [(value >> 8) as u8, value as u8]);
    let rand = scripted(pairs);
    let mut counts = BTreeMap::new();

    for _ in 0..65_536 {
        *counts.entry(rand.below(256).await.unwrap()).or_insert(0) += 1;
    }

    assert_eq!(counts.len(), 256);
    assert!(counts.values().all(|count| *count == 256));

    // 257 outcomes: 65_536 % 257 = 1 pair is discarded, the rest split evenly.
    let pairs = (0..=65_535u32).flat_map(|value| [(value >> 8) as u8, value as u8]);
    let rand = scripted(pairs);
    let mut counts = BTreeMap::new();

    for _ in 0..65_535 {
        *counts.entry(rand.below(257).await.unwrap()).or_insert(0) += 1;
    }

    assert_eq!(counts.len(), 257);
    assert!(counts.values().all(|count| *count == 255));
}

#[tokio::test]
async fn it_discards_the_values_that_would_skew_the_range() {
    // 234 and 255 both sit in the partial block above the last whole multiple of 78, so both are
    // thrown away and the 7 is what comes back.
    let rand = scripted([234, 255, 7]);

    assert_eq!(rand.below(78).await.unwrap(), 7);
}

#[tokio::test]
async fn it_widens_to_more_bytes_when_the_range_needs_them() {
    // 0x01 0x00 read big-endian is 256, and 256 % 1000 is 256.
    let rand = scripted([0x01, 0x00]);

    assert_eq!(rand.below(1000).await.unwrap(), 256);
}

#[tokio::test]
async fn a_range_of_one_is_settled_without_spending_entropy() {
    let source = SequenceSource::new([]);

    assert_eq!(Randomness::from_arc(source.clone()).below(1).await.unwrap(), 0);
    assert_eq!(source.calls(), 0);
}

#[tokio::test]
async fn it_refuses_a_bound_below_one() {
    assert!(is_invalid(real().below(0).await));
    assert!(is_invalid(real().below(-5).await));
}

#[tokio::test]
async fn it_shifts_the_range_for_an_inclusive_minimum_and_maximum() {
    let rand = scripted([0, 1, 2]);

    assert_eq!(rand.int(10, 12).await.unwrap(), 10);
    assert_eq!(rand.int(10, 12).await.unwrap(), 11);
    assert_eq!(rand.int(10, 12).await.unwrap(), 12);
}

#[tokio::test]
async fn int_reaches_both_ends_with_negative_bounds_too() {
    let rand = scripted([0, 1, 2, 3]);

    assert_eq!(rand.int(-2, 1).await.unwrap(), -2);
    assert_eq!(rand.int(-2, 1).await.unwrap(), -1);
    assert_eq!(rand.int(-2, 1).await.unwrap(), 0);
    assert_eq!(rand.int(-2, 1).await.unwrap(), 1);
}

#[tokio::test]
async fn a_range_of_one_value_is_that_value() {
    let source = SequenceSource::new([]);

    assert_eq!(Randomness::from_arc(source.clone()).int(7, 7).await.unwrap(), 7);
    assert_eq!(source.calls(), 0);
}

#[tokio::test]
async fn int_covers_both_ends_of_the_range() {
    let rand = real();
    let mut seen = BTreeSet::new();

    for _ in 0..400 {
        seen.insert(rand.int(1, 6).await.unwrap());
    }

    assert_eq!(seen.into_iter().collect::<Vec<_>>(), vec![1, 2, 3, 4, 5, 6]);
}

#[tokio::test]
async fn int_never_leaves_its_bounds_at_the_extremes_of_the_integer_type() {
    let rand = real();

    for _ in 0..50 {
        let value = rand.int(i64::MAX - 1, i64::MAX).await.unwrap();

        assert!(value == i64::MAX - 1 || value == i64::MAX);
    }

    assert!(is_invalid(rand.int(i64::MIN, i64::MAX).await));
    assert!(is_invalid(rand.int(0, i64::MAX).await));
}

#[tokio::test]
async fn ints_allow_repeats() {
    let rand = scripted([4, 4, 4, 4, 4]);

    assert_eq!(rand.ints(5, 1, 6).await.unwrap().len(), 5);

    let rand = scripted([2, 2, 2]);

    assert_eq!(rand.ints(3, 1, 6).await.unwrap(), vec![3, 3, 3]);
}

#[tokio::test]
async fn a_draw_never_repeats_and_stays_in_range() {
    let rand = real();

    for _ in 0..200 {
        let draw = rand.distinct(7, 78).await.unwrap();

        assert_eq!(draw.len(), 7);
        assert_eq!(draw.iter().collect::<BTreeSet<_>>().len(), 7);
        assert!(draw.iter().all(|value| (0..78).contains(value)));
    }
}

#[tokio::test]
async fn drawing_the_whole_range_returns_a_permutation_of_it() {
    // Takes the shuffle path: rejection sampling would need some 390 draws to land the last few
    // values of 78.
    let mut draw = real().distinct(78, 78).await.unwrap();

    draw.sort_unstable();

    assert_eq!(draw, (0..78).collect::<Vec<i64>>());
}

#[tokio::test]
async fn drawing_a_sliver_of_a_wide_range_works() {
    // Takes the rejection path: building a range of a million to take six of them would be the
    // wrong trade.
    let draw = real().distinct(6, 1_000_000).await.unwrap();

    assert_eq!(draw.len(), 6);
    assert_eq!(draw.iter().collect::<BTreeSet<_>>().len(), 6);
}

#[tokio::test]
async fn drawing_nothing_returns_nothing() {
    assert_eq!(real().distinct(0, 78).await.unwrap(), Vec::<i64>::new());
}

#[tokio::test]
async fn it_refuses_to_draw_more_than_the_range_holds() {
    assert!(is_invalid(real().distinct(80, 78).await));
}

#[tokio::test]
async fn the_deal_is_a_partial_fisher_yates_over_the_range() {
    // 3 of 4 takes the shuffle path (3 > 4 / 2). Position 0 swaps with 0 + below(4), and so on.
    // Bytes 2, 0, 1: pool [0,1,2,3] -> swap(0,2) = [2,1,0,3] -> swap(1,1) -> swap(2,3) = [2,1,3,0].
    let rand = scripted([2, 0, 1]);

    assert_eq!(rand.distinct(3, 4).await.unwrap(), vec![2, 1, 3]);
}

#[tokio::test]
async fn it_refuses_an_empty_range() {
    assert!(is_invalid(real().int(5, 4).await));
}

#[tokio::test]
async fn a_shuffle_keeps_every_item_exactly_once() {
    let items: Vec<char> = ('a'..='j').collect();
    let mut shuffled = real().shuffle(items.clone()).await.unwrap();

    assert_eq!(shuffled.len(), 10);

    shuffled.sort_unstable();

    assert_eq!(shuffled, items);
}

#[tokio::test]
async fn a_shuffle_walks_down_and_swaps_with_a_position_at_or_below() {
    // [a,b,c] with i=2: below(3)=1 -> swap(2,1) = [a,c,b]; i=1: below(2)=0 -> swap(1,0) = [c,a,b].
    let rand = scripted([1, 0]);

    assert_eq!(rand.shuffle(["a", "b", "c"]).await.unwrap(), vec!["c", "a", "b"]);
}

#[tokio::test]
async fn a_shuffle_reaches_every_arrangement() {
    // Three items have six arrangements. Over enough runs all six must show up; a shuffle that
    // walks up and swaps with any position instead of one at or below would still pass a "same
    // items" check while favouring some of these.
    let rand = real();
    let mut seen = BTreeSet::new();

    for _ in 0..600 {
        seen.insert(rand.shuffle(["a", "b", "c"]).await.unwrap().concat());
    }

    assert_eq!(seen.len(), 6);
}

#[tokio::test]
async fn a_shuffle_is_uniform_over_the_permutations_it_can_reach() {
    // Feed every byte pair that the three-item shuffle can consume. below(3) then below(2) over the
    // whole stream must give each of the six arrangements the same count.
    let mut stream = Vec::new();

    for first in 0..255u8 {
        for second in 0..=255u8 {
            stream.push(first);
            stream.push(second);
        }
    }

    let rand = scripted(stream);
    let mut counts = BTreeMap::new();

    // below(3) discards byte 255 (255 values kept); below(2) keeps all 256.
    for _ in 0..(255 * 256) {
        *counts
            .entry(rand.shuffle(["a", "b", "c"]).await.unwrap().concat())
            .or_insert(0u32) += 1;
    }

    assert_eq!(counts.len(), 6);
    assert!(counts.values().all(|count| *count == counts["abc"]));
}

#[tokio::test]
async fn it_picks_items_rather_than_indexes() {
    let suits = ["oros", "copas", "espadas", "bastos"];
    let picked = real().pick(suits, 2).await.unwrap();

    assert_eq!(picked.len(), 2);
    assert_ne!(picked[0], picked[1]);
    assert!(picked.iter().all(|suit| suits.contains(suit)));
}

#[tokio::test]
async fn it_refuses_to_pick_more_than_there_is() {
    assert!(is_invalid(real().pick(["a", "b"], 3).await));
}

#[tokio::test]
async fn it_picks_one() {
    assert!(["a", "b", "c"].contains(&real().one(["a", "b", "c"]).await.unwrap()));
}

#[tokio::test]
async fn it_picks_one_from_the_ends_of_the_list() {
    let rand = scripted([0, 2]);

    assert_eq!(rand.one(["a", "b", "c"]).await.unwrap(), "a");
    assert_eq!(rand.one(["a", "b", "c"]).await.unwrap(), "c");
}

#[tokio::test]
async fn it_refuses_to_pick_from_nothing() {
    assert!(is_invalid(real().one(Vec::<i32>::new()).await));
}

#[tokio::test]
async fn a_float_lands_inside_zero_and_one() {
    let rand = real();

    for _ in 0..200 {
        let value = rand.float().await.unwrap();

        assert!((0.0..1.0).contains(&value));
    }
}

#[tokio::test]
async fn a_float_never_reaches_one_even_with_every_bit_set() {
    let rand = scripted([0xFF; 7]);
    let value = rand.float().await.unwrap();

    assert!(value < 1.0);
    assert_eq!(value, 1.0 - 1.0 / (1u64 << 53) as f64);
}

#[tokio::test]
async fn a_string_uses_only_the_alphabet_given() {
    let out = real().string_with(64, "ab").await.unwrap();

    assert_eq!(out.len(), 64);
    assert!(out.chars().all(|character| character == 'a' || character == 'b'));
}

#[tokio::test]
async fn the_default_alphabet_is_letters_and_digits() {
    let out = real().string(200).await.unwrap();

    assert_eq!(out.len(), 200);
    assert!(out.chars().all(|character| character.is_ascii_alphanumeric()));
}

#[tokio::test]
async fn a_string_of_multibyte_characters_is_made_of_whole_characters() {
    let out = real().string_with(30, "áé€").await.unwrap();

    assert_eq!(out.chars().count(), 30);
    assert!(out.chars().all(|character| "áé€".contains(character)));
}

#[tokio::test]
async fn it_refuses_an_empty_alphabet() {
    assert!(is_invalid(real().string_with(4, "").await));
}

#[tokio::test]
async fn asking_for_no_bytes_does_not_touch_the_source() {
    let source = SequenceSource::new([]);

    assert!(Randomness::from_arc(source.clone()).bytes(0).await.unwrap().is_empty());
    assert_eq!(source.calls(), 0);
}

/// A provider having a bad day can answer with a block of identical bytes. Every draw then returns
/// the same index and a second distinct one never arrives, so without a ceiling this spins until
/// the job's own timeout kills it, with nothing to say why. Failing here instead hands it to the
/// fallback, and the draw still lands.
#[tokio::test]
async fn a_source_stuck_on_one_value_gives_up_instead_of_spinning() {
    let stuck = scripted(vec![7; 100_000]);
    let error = stuck.distinct(5, 78).await.unwrap_err();

    assert!(matches!(error, Error::Unavailable(_)));
    assert!(error.to_string().contains("not varying"));
}

#[tokio::test]
async fn the_ceiling_is_far_above_what_honest_randomness_needs() {
    // The pathological end of the rejection branch: 39 values out of 78, where collisions are
    // commonest before the shuffle strategy takes over.
    let rand = real();

    for _ in 0..300 {
        assert_eq!(rand.distinct(39, 78).await.unwrap().len(), 39);
    }
}

#[tokio::test]
async fn a_source_that_runs_dry_fails_loudly() {
    let error = scripted([1]).bytes(4).await.unwrap_err();

    assert!(matches!(error, Error::Unavailable(_)));
}
