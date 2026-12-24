-- Earlier versions of koillection-rs offered this format, but Legacy PHP does not know it and its
-- pages fail for a user who has it. Its closest format has hyphens.
UPDATE koi_user SET date_format = 'd-m-Y' WHERE date_format = 'd.m.Y';
