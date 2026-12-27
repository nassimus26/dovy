/* A header for run/c_narrow.dovy: results narrower than a register, made
   by arithmetic that leaves more than their bits in it (chapter 15.2). */

static signed char wrap8(signed char a, unsigned short b, float c) {
    return (signed char)(a - (signed char)b + (signed char)c);
}

static unsigned char mix8(unsigned char a, unsigned char b) { return (unsigned char)(a * b + 200); }

static short wrap16(short a, short b) { return (short)(a * b); }

static unsigned short mix16(unsigned short a, unsigned short b) { return (unsigned short)(a - b); }
