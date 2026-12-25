# Koi, with the list of Register

Clickable mockups of the new web app, its public pages and the website that the git export publishes.
All names and entries are invented. `python3 build.py` writes the pages to `out/`; open
`out/index.html` through a web server. `check.js` visits all pages in all states and lists problems.

| File | Contents |
| --- | --- |
| `theme.css` | Colours, type, spacing and all components. The first block has the tokens. |
| `core.js` | Navigation, menus, dialogs and the states of the pages |
| `pages1.js` | Collections, items, forms, search |
| `pages2.js` | Wishlists, albums, tags, loans, inventories, history, statistics, templates, import, settings, administration, sign-in |
| `pages3.js` | Git export, public pages, published website |
| `pages4.js` | Design system with measured contrast |
| `art.js` | Invented entries, drawn covers, icons |

## Decisions

- The side menu has the pages people browse, then tools, then history and statistics. Account,
  settings and administration are behind the avatar. On the phone, a bar at the bottom has
  Collections, Search, Add, Wishlists and More.
- The switch between grid and list stores the display mode that a collection already has. A click on
  a column title sorts for this visit only; the stored order stays in the display settings.
- The list has a side panel from 1,320 px. Below that, a row opens the item. On the phone, rows show
  the name and the first two columns.
- Section headings are the headings that the owner chose.
- Features that are switched off disappear from menus, forms and buttons.
- The published website uses the same tokens and components. Without JavaScript it has no search
  field and no tag filter, and images open as files.

## What it needs beyond the web app

Nothing in the stored data changes, and the URLs stay.

- The mark "Lent" in lists needs the open loan of an item in the item lists. Like `columnValues`, it
  would be an addition for the web app only.
- Artist and rating under the items of a grid come from the chosen columns, which the server already
  sends for lists (`with_columns`).
- The published website needs new styles and small changes of the markup in `site_builder.rs`.
- The fonts Cooper Hewitt Bold and Figtree (both under the Open Font License) must be part of the app
  and of the published website, so that no page loads them from another server. Cooper Hewitt has no
  Cyrillic letters: such titles use another font.
- Custom CSS of administrators may refer to today's variables and classes. The old variable names
  can stay as aliases, but the old classes will not all exist.
- Labels change ("Add item", "Lent out"). Most browser tests use `data-testid`, which stays. About
  20 files in `e2e/tests/rust/ui` also look for headings, labels or classes and need the new ones.
  The tests in `e2e/tests/shared` use the adapters and names that the tests enter, so they should
  need changes only in `e2e/adapters/yew-spa.ts`, for example where an entry moved into a menu.
