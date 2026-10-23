# Fixtures

Recorded live on 2026-10-22 with curl and the crate's User-Agent:
`openalex.json` (+ `openalex.headers`), `arxiv.xml`, `wikipedia.json`.

Hand-written, not recorded:
- `tavily.json`: there is no Tavily key; built from the documented response
  schema (docs.tavily.com, search endpoint).
- `ddg*.html`: curl gets DuckDuckGo's 202 anti-bot page, so these follow the
  markup in `.planning/research/STACK.md` (`div.result`, `a.result__a`,
  `a.result__snippet`); `ddg_uddg.html` uses the older `uddg=` redirect hrefs.
- `arxiv_error.xml`: the documented shape of an arXiv API error (HTTP 200,
  one entry titled `Error`).
