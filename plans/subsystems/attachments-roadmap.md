# Attachments Roadmap

Status: M001 closed.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001.

## Owner / invariants

Own local file ingestion, hash-based/confined storage, MIME verification, image/file UI affordances, quota enforcement and message-to-attachment references. Never assume provider multimodal support; never transmit unsupported files silently, store arbitrary paths, or allow executable/browser-active uploads to run.

## State and milestones

**M001 — Bounded attachments and capability-gated image message path** (capability; closed). Upload/preview/remove images and basic files, attach to immutable message parts, support images only on explicitly qualified multimodal provider paths. Files not natively understood by a model remain downloadable local attachments, not silently injected in prompts. Attachment bytes remain deferred from JSON portability until a consistent Local Ops backup contract exists. See `plans/closure/attachments/001-status.md`.

## Acceptance / risks

Multipart limits, content sniffing, image size/dimension limits, safe filenames, file URL isolation, garbage-collection safety, capability negatives and restart consistency verified. General Office/PDF extraction and OCR are deferred to a separate knowledge roadmap.
