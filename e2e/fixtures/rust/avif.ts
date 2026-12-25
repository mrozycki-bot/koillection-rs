/**
 * An AVIF image of 700 x 560 pixels by avifenc. Thumbnails are kept only if they are smaller than the
 * original, so an empty `free` box of 100 kB follows, which readers skip.
 */
export function createTestAvif(): Buffer {
  const padding = Buffer.alloc(100_000);
  padding.writeUInt32BE(padding.length, 0);
  padding.write('free', 4);
  return Buffer.concat([Buffer.from(IMAGE, 'base64'), padding]);
}

/** The width and height of an AVIF image that is not turned. */
export function avifSize(image: Buffer): [number, number] {
  if (image.toString('latin1', 4, 12) !== 'ftypavif') {
    throw new Error('Not an AVIF image');
  }
  const property = image.indexOf('ispe');
  return [image.readUInt32BE(property + 8), image.readUInt32BE(property + 12)];
}

const IMAGE = [
  'AAAAIGZ0eXBhdmlmAAAAAGF2aWZtaWYxbWlhZk1BMUIAAADrbWV0YQAAAAAAAAAhaGRscgAAAAAAAAAAcGljdAAAAA',
  'AAAAAAAAAAAAAAAAAOcGl0bQAAAAAAAQAAAB5pbG9jAAAAAEQAAAEAAQAAAAEAAAETAAAB/AAAAChpaW5mAAAAAAAB',
  'AAAAGmluZmUCAAAAAAEAAGF2MDFDb2xvcgAAAABqaXBycAAAAEtpcGNvAAAAFGlzcGUAAAAAAAACvAAAAjAAAAAQcG',
  'l4aQAAAAADCAgIAAAADGF2MUOBBAwAAAAAE2NvbHJuY2x4AAEADQAGgAAAABdpcG1hAAAAAAAAAAEAAQQBAoMEAAAC',
  'BG1kYXQSAAoKGSZruL2iAhoNCDLrAxheHh4YhhJJJJlVVAAgADkBwhApkJQSNoywC1GyOt2NppbcGiF+a1bVjR9Pxe',
  'WhtNi/TupjOc1NLqyeQdKMnGl01RhLHjr+wWkF3JAuY0ulG1nwvcnNCOU2faSJwh8DrnkEpyLAk8TZGbgLsXZQfaGA',
  'Nd4h0a+dYvCf4jyY9eLEL8ewb0EG7wW3AH9gQtvzhD4jxqmv+TvWKOH404kNuVyedn3d8V1LyOzSSP8YcdqM3YZNLU',
  'yaVpCCdt9LMdM9rEPbzkgqwERSJwsqGtEAtLAmUYGdNmB4MJwaIszKkHyFkeKcXQtSraXO313ggOotUSYP4M3w2cJL',
  'QlD9DNbW+5btMFVdRk/bxQIJRa1MyKjo+Cboqco0+MWJHlw2BavtUArBgC7qtifb3Jg4Fa46/kRSnz/apZd03GsTDJ',
  'OgJ89sihCxkJGBwQw80sDCECmPekIJ9qlW+oW3kZtiocV0UecIPRA+4E3IkRv9rOEXC3um1zjrk4LBPUJiAt8Ymuig',
  '0zHPMUwy0xuS8Yywckudt0QJBwHVS1N82zNqe3KyUXKBZmD5axD0AcXxUFa1xrmpRStSpjTAM96oBDDiG/bQ66eivU',
  'cpYgFFiyQasqqarFD5esK93/se3YSHcZ5KK+W1OobdxH8G5DeaMvk8',
].join('');
