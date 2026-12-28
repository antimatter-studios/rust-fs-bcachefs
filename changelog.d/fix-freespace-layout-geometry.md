### Security

- **Writes validate freespace and superblock-layout geometry before writing.** A free run outside the member's buckets or over superblock metadata, or a layout copy past the device or overlapping another, is refused with the image unchanged, and sector-to-byte conversions are checked.
