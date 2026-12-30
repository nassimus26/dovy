rm -f film.done; for b in night,each,fast,close usual,start,die,test meet,fail,past,ask code,py,eco,web; do node film.mjs $PWD $b > film-${b%%,*}.log 2>&1 & done; wait; echo ok > film.done
