#version 150
// expect-validation: index-out-of-range
void main(){ float a[3]; a[3] = 0.0; }
