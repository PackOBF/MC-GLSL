// expect: 4:1 unsupported directive-in-construct
void main() {
    float x = 1.0
#ifdef A
    + 1.0
#endif
    ;
}
