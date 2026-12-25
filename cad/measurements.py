"""Reads measurements.toml: the sizes of the bought parts (edit that file, not this one)."""
import tomllib
from pathlib import Path

FILE = Path(__file__).parent / "measurements.toml"

with open(FILE, "rb") as f:
    M = tomllib.load(f)


def get(section):
    return M[section]
