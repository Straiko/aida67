/* Minimal zero-dependency QR Code (Byte mode, ECC-L, Versions 1..10) for offline canvas rendering. */
(function (root) {
  'use strict';

  // Total codewords & ECC codewords per block for ECC level L (versions 1..10).
  var VERSIONS = {
    1: { data: 19, ecc: 7, blocks: [19], align: [] },
    2: { data: 34, ecc: 10, blocks: [34], align: [6, 18] },
    3: { data: 55, ecc: 15, blocks: [55], align: [6, 22] },
    4: { data: 80, ecc: 20, blocks: [80], align: [6, 26] },
    5: { data: 108, ecc: 26, blocks: [108], align: [6, 30] },
    6: { data: 136, ecc: 18, blocks: [68, 68], align: [6, 34] },
    7: { data: 156, ecc: 20, blocks: [78, 78], align: [6, 22, 38] },
    8: { data: 194, ecc: 24, blocks: [97, 97], align: [6, 24, 42] },
    9: { data: 232, ecc: 30, blocks: [116, 116], align: [6, 26, 46] },
    10: { data: 274, ecc: 18, blocks: [68, 68, 69, 69], align: [6, 28, 50] },
  };

  var EXP = new Array(512);
  var LOG = new Array(256);
  (function initGF() {
    var x = 1;
    for (var i = 0; i < 255; i += 1) {
      EXP[i] = x;
      LOG[x] = i;
      x <<= 1;
      if (x & 0x100) x ^= 0x11d;
    }
    for (var j = 255; j < 512; j += 1) {
      EXP[j] = EXP[j - 255];
    }
  })();

  function gfMul(a, b) {
    if (a === 0 || b === 0) return 0;
    return EXP[LOG[a] + LOG[b]];
  }

  function rsGenerator(degree) {
    var poly = [1];
    for (var i = 0; i < degree; i += 1) {
      var next = new Array(poly.length + 1).fill(0);
      for (var j = 0; j < poly.length; j += 1) {
        next[j] ^= poly[j];
        next[j + 1] ^= gfMul(poly[j], EXP[i]);
      }
      poly = next;
    }
    return poly;
  }

  function rsRemainder(data, eccLen) {
    var gen = rsGenerator(eccLen);
    var res = data.slice();
    for (var i = 0; i < eccLen; i += 1) res.push(0);
    for (var k = 0; k < data.length; k += 1) {
      var factor = res[k];
      if (factor !== 0) {
        for (var g = 0; g < gen.length; g += 1) {
          res[k + g] ^= gfMul(gen[g], factor);
        }
      }
    }
    return res.slice(data.length);
  }

  function pickVersion(byteLen) {
    for (var v = 1; v <= 10; v += 1) {
      var capBits = VERSIONS[v].data * 8;
      var headerBits = 4 + (v <= 9 ? 8 : 16);
      if (headerBits + byteLen * 8 <= capBits) return v;
    }
    throw new Error('URL too long for compact QR code');
  }

  function buildCodewords(bytes, version) {
    var info = VERSIONS[version];
    var bits = [];
    function pushBits(val, count) {
      for (var i = count - 1; i >= 0; i -= 1) {
        bits.push((val >> i) & 1);
      }
    }
    pushBits(0b0100, 4); // Byte mode
    pushBits(bytes.length, version <= 9 ? 8 : 16);
    for (var i = 0; i < bytes.length; i += 1) pushBits(bytes[i], 8);

    var maxBits = info.data * 8;
    var term = Math.min(4, maxBits - bits.length);
    for (var t = 0; t < term; t += 1) bits.push(0);
    while (bits.length % 8 !== 0) bits.push(0);

    var data = [];
    for (var b = 0; b < bits.length; b += 8) {
      var byte = 0;
      for (var k = 0; k < 8; k += 1) byte = (byte << 1) | bits[b + k];
      data.push(byte);
    }
    var pads = [0xec, 0x11];
    var p = 0;
    while (data.length < info.data) {
      data.push(pads[p % 2]);
      p += 1;
    }

    var blocksData = [];
    var blocksEcc = [];
    var offset = 0;
    for (var bi = 0; bi < info.blocks.length; bi += 1) {
      var size = info.blocks[bi];
      var slice = data.slice(offset, offset + size);
      offset += size;
      blocksData.push(slice);
      blocksEcc.push(rsRemainder(slice, info.ecc));
    }

    var out = [];
    var maxData = Math.max.apply(null, info.blocks);
    for (var ci = 0; ci < maxData; ci += 1) {
      for (var bd = 0; bd < blocksData.length; bd += 1) {
        if (ci < blocksData[bd].length) out.push(blocksData[bd][ci]);
      }
    }
    for (var ei = 0; ei < info.ecc; ei += 1) {
      for (var be = 0; be < blocksEcc.length; be += 1) {
        out.push(blocksEcc[be][ei]);
      }
    }
    return out;
  }

  function makeMatrix(text) {
    var bytes = Array.from(new TextEncoder().encode(text));
    var version = pickVersion(bytes.length);
    var info = VERSIONS[version];
    var size = version * 4 + 17;
    var grid = Array.from({ length: size }, function () {
      return new Array(size).fill(null);
    });
    var reserved = Array.from({ length: size }, function () {
      return new Array(size).fill(false);
    });

    function setFunc(r, c, dark) {
      if (r < 0 || c < 0 || r >= size || c >= size) return;
      grid[r][c] = dark ? 1 : 0;
      reserved[r][c] = true;
    }

    function placeFinder(top, left) {
      for (var r = -1; r <= 7; r += 1) {
        for (var c = -1; c <= 7; c += 1) {
          var inside = r >= 0 && r <= 6 && c >= 0 && c <= 6;
          var border = r === 0 || r === 6 || c === 0 || c === 6;
          var center = r >= 2 && r <= 4 && c >= 2 && c <= 4;
          setFunc(top + r, left + c, inside && (border || center));
        }
      }
    }

    placeFinder(0, 0);
    placeFinder(0, size - 7);
    placeFinder(size - 7, 0);

    for (var i = 8; i < size - 8; i += 1) {
      setFunc(6, i, i % 2 === 0);
      setFunc(i, 6, i % 2 === 0);
    }

    var aligns = info.align;
    for (var ar = 0; ar < aligns.length; ar += 1) {
      for (var ac = 0; ac < aligns.length; ac += 1) {
        var r0 = aligns[ar];
        var c0 = aligns[ac];
        if (reserved[r0][c0]) continue;
        for (var dr = -2; dr <= 2; dr += 1) {
          for (var dc = -2; dc <= 2; dc += 1) {
            var isDark = Math.max(Math.abs(dr), Math.abs(dc)) !== 1;
            setFunc(r0 + dr, c0 + dc, isDark);
          }
        }
      }
    }

    // Reserve format info + dark module.
    for (var fi = 0; fi <= 8; fi += 1) {
      if (!reserved[8][fi]) setFunc(8, fi, false);
      if (!reserved[fi][8]) setFunc(fi, 8, false);
    }
    for (var fj = 0; fj < 8; fj += 1) {
      setFunc(8, size - 1 - fj, false);
      if (fj < 7) setFunc(size - 1 - fj, 8, false);
    }
    setFunc(size - 8, 8, true);

    var codewords = buildCodewords(bytes, version);
    var bitIdx = 0;
    var totalBits = codewords.length * 8;
    var up = true;
    for (var col = size - 1; col >= 1; col -= 2) {
      if (col === 6) col -= 1;
      for (var step = 0; step < size; step += 1) {
        var row = up ? size - 1 - step : step;
        for (var dc2 = 0; dc2 < 2; dc2 += 1) {
          var cc = col - dc2;
          if (reserved[row][cc]) continue;
          var bit = 0;
          if (bitIdx < totalBits) {
            bit = (codewords[bitIdx >> 3] >> (7 - (bitIdx & 7))) & 1;
            bitIdx += 1;
          }
          // Apply mask pattern 0: (row + col) % 2 === 0.
          if ((row + cc) % 2 === 0) bit ^= 1;
          grid[row][cc] = bit;
        }
      }
      up = !up;
    }

    // Precomputed BCH format bits for ECC-L (01) + Mask 0 (000) masked with 101010000010010 = 0x77C4.
    var fmt = 0x77c4;
    var posA = [
      [8, 0], [8, 1], [8, 2], [8, 3], [8, 4], [8, 5], [8, 7], [8, 8],
      [7, 8], [5, 8], [4, 8], [3, 8], [2, 8], [1, 8], [0, 8],
    ];
    for (var k = 0; k < 15; k += 1) {
      var val = (fmt >> (14 - k)) & 1;
      grid[posA[k][0]][posA[k][1]] = val;
      if (k < 7) {
        grid[size - 1 - k][8] = val;
      } else {
        grid[8][size - 15 + k] = val;
      }
    }

    return grid;
  }

  function draw(canvas, text) {
    var grid = makeMatrix(text);
    var size = grid.length;
    var quiet = 4;
    var ctx = canvas.getContext('2d');
    var px = canvas.width;
    var cell = px / (size + quiet * 2);

    ctx.fillStyle = '#FFFFFF';
    ctx.fillRect(0, 0, px, px);
    ctx.fillStyle = '#0B0D12';
    for (var r = 0; r < size; r += 1) {
      for (var c = 0; c < size; c += 1) {
        if (grid[r][c] === 1) {
          ctx.fillRect(
            Math.floor((c + quiet) * cell),
            Math.floor((r + quiet) * cell),
            Math.ceil(cell),
            Math.ceil(cell)
          );
        }
      }
    }
  }

  root.AidaQR = { draw: draw, makeMatrix: makeMatrix };
})(window);
