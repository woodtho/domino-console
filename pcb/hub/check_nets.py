"""Check the saved board's pin-to-net map against the hub circuit (run with KiCad's Python)."""
import sys
import pcbnew
b = pcbnew.LoadBoard(sys.argv[1] if len(sys.argv) > 1 else "domino-hub.kicad_pcb")
want = {
    "+5V": {"J1.3", "J2.1", "J3.2", "U1.14", "C1.1", "C2.1", "J4.9", "J4.10", "TP4.1", "R2.1"},
    "GND": {"J1.1", "J2.2", "J3.1", "U1.7", "U1.1", "U1.4", "U1.10", "U1.13", "C1.2", "C2.2",
            "J4.5", "J4.8", "TP3.1", "LED1.1", "JA2.2", "JA3.2", "JA4.2"},
    "DATA_IN": {"J1.2", "U1.2", "TP2.1"},
    "DATA_BUF": {"U1.3", "R1.1", "TP1.1"},
    "LED_DATA": {"R1.2", "J2.3"},
    "EXP_2A": {"U1.5", "J4.2", "JA2.1"},
    "EXP_2Y": {"U1.6", "J4.1"},
    "EXP_3A": {"U1.9", "J4.4", "JA3.1"},
    "EXP_3Y": {"U1.8", "J4.3"},
    "EXP_4A": {"U1.12", "J4.7", "JA4.1"},
    "EXP_4Y": {"U1.11", "J4.6"},
    "PWR_LED": {"R2.2", "LED1.2"},
}
got = {}
for fp in b.GetFootprints():
    for p in fp.Pads():
        if not p.GetNumber():
            continue
        got.setdefault(p.GetNetname(), set()).add(f"{fp.GetReference()}.{p.GetNumber()}")
ok = True
for net in sorted(set(want) | set(got)):
    w, g = want.get(net, set()), got.get(net, set())
    if w != g:
        ok = False
        print(f"MISMATCH {net!r}: missing {sorted(w - g)} extra {sorted(g - w)}")
    else:
        print(f"ok  {net or '(not connected)':10} {len(g):2} pins")
print("NETLIST MATCHES THE CIRCUIT" if ok else "NETLIST DOES NOT MATCH")
sys.exit(0 if ok else 1)
