# Microsoft Store listing (STORE-008)

Everything Partner Center asks for when TUMR is submitted to the Microsoft Store, ready to copy.

| File | What it holds | Partner Center page |
|---|---|---|
| `listing.md` | Name, description, features, search terms, what's new, requirements, links | Store listings |
| `properties.md` | Category, privacy policy, support, system requirements, pricing | Properties, Pricing and availability |
| `age-rating.md` | Answers for the age rating questionnaire (IARC) | Age ratings |
| `certification-notes.md` | Notes for the reviewers: full trust, downloads, admin prompt | Submission options |
| `make-images.py` | Builds the Store images into `images/` | Store listings (images) |
| `source-shots/` | The owner's screenshots of the real app (not in git), see below | — |
| `images/` | Generated, not in git: run `python store-listing/make-images.py` | Store listings (images) |

The package itself comes from `scripts/build-msix.ps1` (STORE-007) with the identity Partner
Center assigns (STORE-006).

## Screenshots to take (real app, current version)

Take them from the installed desktop app with a real emulator or phone and a sample app running,
window maximised (1920 x 1080 or larger), with Win+Shift+S → window. Save them as PNG in
`store-listing/source-shots/` with these names:

| File | What it shows |
|---|---|
| `1-editor-and-preview.png` | VS Code (or another editor) with the docked live preview beside it, the app on screen |
| `2-problems.png` | The preview with a build or runtime problem: the banner and the Problems panel with file and line |
| `3-plan.png` | The setup wizard's plan step: the tools with sizes and licences |
| `4-agents.png` | The setup wizard's agent step: the coding agents with Connect |
| `5-home.png` | The home screen with a running project and "Your agent's work" |

Nothing private in them: no other windows, no personal file paths beyond the sample, no tokens.
