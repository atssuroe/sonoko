//! Franchises compared with AniDB's relations.

use std::collections::HashMap;

use sonoko_franchise::{AnimeFacts, AnimeKind, Audit, Misplaced, Placed, Policy, Relation, RelationEdge, audit};

fn check(relations: &[(i64, i64, Relation)], franchises: &[(i64, &[i64])]) -> Audit {
    let placed: Vec<Placed> = franchises.iter().map(|(id, aids)| Placed { id: *id, anchor_aid: aids[0], aids: aids.to_vec() }).collect();
    // Anime from 900 on are not in Shoko.
    let known = relations.iter().flat_map(|(a, b, _)| [*a, *b]).chain(placed.iter().flat_map(|one| one.aids.clone()));
    let anime: HashMap<i64, AnimeFacts> = known
        .filter(|aid| *aid < 900)
        .map(|aid| {
            let title = format!("Anime {aid}");
            (aid, AnimeFacts { aid, kind: AnimeKind::TvSeries, title, start: None, end: None, eps_regular: None, start_text: None })
        })
        .collect();
    let edges: Vec<RelationEdge> =
        relations.iter().map(|&(aid, related_aid, relation)| RelationEdge { aid, related_aid, relation }).collect();
    audit(&anime, &edges, &Policy::default(), &placed)
}

fn moves(found: &Audit) -> Vec<(i64, i64, Option<i64>)> {
    found.misplaced.iter().map(|one: &Misplaced| (one.aid, one.from, one.to)).collect()
}

use Relation::{AlternativeVersion, Prequel, SameSetting, Sequel, SideStory};

#[test]
fn franchises_as_anidb_has_them_are_in_place() {
    let relations = [(1, 2, Sequel), (2, 3, SideStory), (1, 5, SameSetting), (1, 6, AlternativeVersion), (2, 901, Sequel)];
    let found = check(&relations, &[(10, &[1, 2, 3]), (11, &[5]), (12, &[6])]);
    assert_eq!(moves(&found), []);
    assert_eq!(found.missing.into_iter().collect::<Vec<_>>(), [901]);
}

#[test]
fn a_part_split_off_belongs_with_the_rest() {
    let relations = [(1, 2, Sequel), (2, 3, Sequel), (3, 4, SideStory)];
    let found = check(&relations, &[(10, &[1, 2]), (11, &[4])]);
    assert_eq!(moves(&found), [(4, 11, Some(10))]);
    // Over an anime that is in no franchise; from each anime's side, though AniDB gave only the other.
    let path: Vec<_> = found.misplaced[0].path.iter().map(|edge| (edge.aid, edge.related_aid, edge.relation)).collect();
    assert_eq!(path, [(4, 3, Relation::ParentStory), (3, 2, Prequel)]);
    assert_eq!(found.misplaced[0].group, [1, 2]);
}

#[test]
fn an_unrelated_anime_belongs_in_its_own_franchise_or_in_none_there_yet() {
    let relations = [(1, 2, Sequel), (3, 4, Sequel), (5, 6, Sequel)];
    let found = check(&relations, &[(10, &[1, 2, 4, 5, 6]), (11, &[3])]);
    assert_eq!(moves(&found), [(4, 10, Some(11)), (5, 10, None), (6, 10, None)]);
    assert_eq!((found.misplaced[1].path.len(), &found.misplaced[1].group), (0, &vec![6]));
}

#[test]
fn a_franchise_is_one_groups_only() {
    // Most of 3-5 was put with 1 and 2: that is not where they belong, even so.
    let relations = [(1, 2, Sequel), (3, 4, Sequel), (4, 5, Sequel), (6, 7, Sequel), (7, 8, Sequel)];
    let found = check(&relations, &[(10, &[1, 2, 6, 7, 8, 3, 4]), (11, &[5])]);
    assert_eq!(moves(&found), [(1, 10, None), (2, 10, None), (3, 10, Some(11)), (4, 10, Some(11))]);
    // Even halves stay with the franchise built from one of them, then the older.
    let halves = [(1, 2, Sequel), (3, 4, Sequel)];
    assert_eq!(moves(&check(&halves, &[(10, &[3, 4, 1, 2])])), [(1, 10, None), (2, 10, None)]);
    assert_eq!(moves(&check(&halves, &[(10, &[1]), (11, &[2]), (12, &[3, 4])])), [(2, 11, Some(10))]);
}
