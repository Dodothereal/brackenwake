use std::hint::black_box;
use std::time::Instant;

use super::{BufWriter, File, Path, Result, Write, fs};
use crate::inventory::{Inventory, RECIPES, Recipe, SLOTS, Stack};
use crate::world::Block;

const SAMPLES: usize = 240;

pub fn benchmark(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut trace = BufWriter::new(File::create(path)?);
    writeln!(trace, "case,sample,bounded_ns,descending_ns,output")?;
    let boards = RECIPES
        .iter()
        .find(|recipe| recipe.id == "saw-boards")
        .unwrap();
    let marble = RECIPES
        .iter()
        .find(|recipe| recipe.id == "press-marbled-brick")
        .unwrap();

    let mut starter = Inventory::starter();
    assert_eq!(starter.insert(Block::Log, 16), 0);
    let mut full = Inventory::default();
    full.slots.fill(Some(Stack {
        block: Block::Log,
        count: 64,
    }));
    let mut mixed = Inventory::default();
    for (index, pocket) in mixed.slots.iter_mut().enumerate() {
        let block = [Block::Brick, Block::Chalk, Block::Clay, Block::Stone][index % 4];
        let count = (index as u16 * 21 + 18) % 64 + 1;
        *pocket = Some(Stack { block, count });
    }

    for (name, original, recipe) in [
        ("starter", starter, boards),
        ("full-sawmill", full, boards),
        ("mixed-capacity", mixed, marble),
    ] {
        for sample in 0..SAMPLES {
            let mut bounded = original.clone();
            let mut descending = original.clone();
            let time = |stock: &mut Inventory,
                        method: fn(&mut Inventory, &Recipe) -> Option<u16>| {
                let start = Instant::now();
                let result = black_box(method(black_box(stock), black_box(recipe)));
                (result, start.elapsed().as_nanos())
            };
            let (new, old) = if sample.is_multiple_of(2) {
                let new = time(&mut bounded, Inventory::craft_maximum);
                let old = time(&mut descending, descending_craft);
                (new, old)
            } else {
                let old = time(&mut descending, descending_craft);
                let new = time(&mut bounded, Inventory::craft_maximum);
                (new, old)
            };
            assert_eq!(new.0, old.0, "{name}");
            assert_eq!(bounded.slots, descending.slots, "{name}");
            assert_eq!(bounded.cursor, descending.cursor, "{name}");
            writeln!(
                trace,
                "{name},{sample},{},{},{}",
                new.1,
                old.1,
                new.0.unwrap_or(0)
            )?;
        }
    }
    trace.flush()?;
    println!(
        "Recorded {} matching batch decisions in {}",
        SAMPLES * 3,
        path.display()
    );
    Ok(())
}

fn descending_craft(inventory: &mut Inventory, recipe: &Recipe) -> Option<u16> {
    let mut upper = (64 * SLOTS as u16).checked_div(recipe.output.count)?;
    for &(block, _) in recipe.inputs {
        let needed = recipe
            .inputs
            .iter()
            .filter(|(item, _)| *item == block)
            .try_fold(0_u16, |sum, &(_, amount)| sum.checked_add(amount))?;
        upper = upper.min(inventory.owned(block).checked_div(needed)?);
    }
    (1..=upper)
        .rev()
        .find_map(|count| inventory.craft_quantity(recipe, count))
}
