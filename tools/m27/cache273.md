# 27.3 (26C5056a) dyld cache patches

`cacheport.py` ports the 27.2.1 cache patch sites by symbol+offset (or surrounding bytes) between the two
extracted x86 caches. The SkyLight sites were re-found by hand: 27.3 decodes the header byte as
`decode<unsigned char>` instead of `decode<bool>` and the stack frame moved by 0x80, same structure.

| was | 27.3 file offset | bytes | becomes |
|---|---|---|---|
| fix40 UseIOPresentment | 127250272 (0x795af60) | 803d16 | 31c0c3 |
| fix42 MetalDevice assert | 127477335 (0x7992657) | 740a | 9090 |
| fix43 header byte decode call | 96363027 (0x5be6213) | e8c030faff | 0f1f440000 |
| fix45 mode gate imm | 96365144 (0x5be6a58) | 05 | 7f |
| fix45 record gate imm | 96366544 (0x5be6fd0) | 04 | 7f |
| fix63 ogl prepare_layers_roi assert | 287514501 (0x11231f85) | 0f847b0f0000 | 660f1f440000 |

All are in the main file `System/Library/dyld/dyld_shared_cache_x86_64`. The patched copy is
`~/aiyansclaude-work/m27/cache273/` and its 4 KiB re-signature is in `fixpay273/`. Not verified in a boot yet:
whether 27.3's x86 CoreDisplay still writes the older display-state format (if it does not, drop fix43/45).
