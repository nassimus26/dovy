# look.sh SCENE P P P P: four stills in one picture (P: a part of the scene, 25 for 25%)
s=$1; node film.mjs $PWD $s $2% $3% $4% $5%; cd still; ffmpeg -v error -y -i $s-$2.jpg -i $s-$3.jpg -i $s-$4.jpg -i $s-$5.jpg -filter_complex "[0]scale=960:-1[a];[1]scale=960:-1[b];[2]scale=960:-1[c];[3]scale=960:-1[d];[a][b]hstack[x];[c][d]hstack[y];[x][y]vstack" ../look-$s.jpg
