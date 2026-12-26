// The world engine, for the phone app. Every call takes and returns UTF-8
// C strings; every returned string is JSON, freed with tw_free_string.
// A reply is {"ok": <value>} or {"error": "<what went wrong>"}.
// One TWWorld is used from one thread at a time.

#ifndef TAPESTRY_WORLD_H
#define TAPESTRY_WORLD_H

typedef struct TWWorld TWWorld;

// Opens the world package at `package` as `device` (a short name for this
// device's files), its mirror under `cache`. With `create` non-zero, an
// empty world is made there first if there is none. NULL on failure, with
// the reason in *error (free it).
TWWorld *tw_open(const char *package, const char *device, const char *cache, int create, char **error);
void tw_close(TWWorld *world);

// {"ok": {"name": ..., "id": ...}}
char *tw_manifest(TWWorld *world);
// {"ok": [{"rel", "title", "folder", "body", "created", "modified", "ink"}, ...]}, newest first.
char *tw_list(TWWorld *world);
// Saves `body` typed over `base` (the body as last read): {"ok": "<body as it now stands>"}.
char *tw_save_body(TWWorld *world, const char *rel, const char *base, const char *body);
// {"ok": "<rel of the new note>"}; `created` is an ISO date-time.
char *tw_create(TWWorld *world, const char *folder, const char *body, const char *created);
// {"ok": null}
char *tw_delete(TWWorld *world, const char *rel);
// Takes in what other devices saved: {"ok": ["<changed rel>", ...]}.
char *tw_poll(TWWorld *world);

void tw_free_string(char *s);

#endif
