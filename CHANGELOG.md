# Changelog

## 0.1.1 - 2026-12-19

The validator now distinguishes additional out-of-profile constructs from malformed input. For example, a vector built from other vectors and an image sample with extra coordinate components can return `Unsupported`. Callers can send these cases to a full validator instead of discarding a valid shader.

## 0.1.0

First release.
