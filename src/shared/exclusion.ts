/**
 * What a connection keeps of the exclusions from searches (glossary, "excluded from searches"; D70): `excluded` on a
 * whole connection, and `exclusions`, the keys of its MongoDB databases (`archive`) and collections (`shop.logs`; a
 * GridFS bucket by its `.files` collection). How the list is read from a file and kept in order is here, where the
 * stored files, the features and the window all reach it (`tree.excluded`).
 */

/** The keys excluded from searches: database names and `<database>.<collection>`, sorted, without repeats. */
export type Exclusions = readonly string[];
