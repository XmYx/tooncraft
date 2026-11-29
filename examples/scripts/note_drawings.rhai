// Note where each drawing of the current layer starts: "<layer> 1", "<layer> 2", …
// Uses the object API. Frames that already have a note keep it.
let s = shot();
let layer = s.layer;
let n = 0;
for d in layer.exposures() {
    n += 1;
    if s.note(d.frame) == () {
        s.set_note(d.frame, `${layer.name} ${n}`);
    }
}
print(`${layer.name}: noted ${n} drawings`);
