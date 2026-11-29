#version 150
// expect-validation: invalid-swizzle
void main(){ vec2 v = vec2(1); v.xr; }
